use super::args::core_bytes_argument;
use super::args::{handle_type, opaque_argument};
use super::default_deserialization::{
    render_fallible_deser_line, render_ok_expression, render_term_deser_line, vec_deser_lines,
};
use super::shared::{
    render_deser_line, render_named_deser_line, render_preamble, render_result_body, render_wrapped_body,
    resolve_core_type_path,
};
use crate::backends::rustler::gen_bindings::types::gen_rustler_wrap_return;
use crate::backends::rustler::template_env;
use crate::backends::rustler::type_map::RustlerMapper;
use crate::codegen::doc_emission;
use crate::codegen::shared;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{CoreWrapper, FunctionDef, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// The explicit scheduler lists from `[crates.elixir]`, passed as one value so the NIF
/// generator stays under the argument-count budget.
pub struct SchedulerConfig<'a> {
    pub cpu_bound: &'a AHashSet<String>,
    pub io_bound: &'a AHashSet<String>,
    pub normal: &'a AHashSet<String>,
}

/// Which BEAM scheduler a synchronous NIF runs on.
#[derive(Clone, Copy)]
pub(in crate::backends::rustler) enum NifScheduler {
    /// A normal scheduler thread, shared with every process scheduled there.
    Normal,
    /// A dirty CPU thread, for work that can outlive a scheduler slice.
    DirtyCpu,
    /// A dirty IO thread, for work that waits on the network or the disk instead of computing.
    DirtyIo,
}

impl NifScheduler {
    /// The `#[rustler::nif]` template that pins the NIF to this scheduler.
    pub(in crate::backends::rustler) fn template(self) -> &'static str {
        match self {
            Self::Normal => "nif_function.rs.jinja",
            Self::DirtyCpu => "dirty_cpu_nif_function.rs.jinja",
            Self::DirtyIo => "dirty_io_nif_function.rs.jinja",
        }
    }
}

/// Pick the BEAM scheduler for a synchronous free function NIF.
///
/// A plain `#[rustler::nif]` shares a normal scheduler thread with every process scheduled onto
/// it. They all wait until the NIF returns. A free function is a direct entry point into the core
/// crate. The generator cannot see its body, so a call it delegates to is assumed to be able to
/// outlive a scheduler slice (parsing, converting, extracting, blocking on a download). The
/// signature is no evidence either way: `process(source: String)` and the zero-argument
/// `manifest_languages()` both do real work, and a `Bytes` parameter does not prove it.
///
/// The explicit `[crates.elixir]` lists win: `normal_scheduler_functions` keeps a trivial accessor
/// on a normal scheduler, `io_bound_functions` moves a download to the IO pool. The one shape left
/// on a normal scheduler by default is a body with no call into the core at all (a stub the
/// generator could not delegate), because it cannot hold the thread past the NIF boundary itself.
/// ~keep
pub(in crate::backends::rustler) fn classify_free_nif(
    func: &FunctionDef,
    scheduler: &SchedulerConfig<'_>,
    calls_core: bool,
) -> NifScheduler {
    classify_nif(&func.name, scheduler, calls_core)
}

/// Pick the BEAM scheduler for any generated NIF, keyed by the NIF name a consumer would list.
///
/// Shared by free functions and by the free NIFs generated from a value type's methods: both are
/// direct entry points into the core crate, so both use the same explicit lists and the same
/// default. An opaque method is always a live-resource call and a non-opaque one still runs a
/// method on a deserialized core value, which can compile a user-supplied regex or touch the
/// filesystem -- not a cheap field read. `normal_scheduler_functions` is the opt-out for a
/// genuinely trivial accessor, so keep it first: an explicit choice beats every default. ~keep
pub(in crate::backends::rustler) fn classify_nif(
    name: &str,
    scheduler: &SchedulerConfig<'_>,
    calls_core: bool,
) -> NifScheduler {
    if scheduler.normal.contains(name) {
        return NifScheduler::Normal;
    }
    if scheduler.io_bound.contains(name) {
        return NifScheduler::DirtyIo;
    }
    if scheduler.cpu_bound.contains(name) {
        return NifScheduler::DirtyCpu;
    }
    if calls_core {
        return NifScheduler::DirtyCpu;
    }
    NifScheduler::Normal
}

/// Generate a Rustler NIF free function using the shared TypeMapper.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::rustler::gen_bindings) fn gen_nif_function(
    func: &FunctionDef,
    mapper: &RustlerMapper,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_import: &str,
    scheduler: &SchedulerConfig<'_>,
    types_by_name: &AHashMap<&str, &TypeDef>,
) -> String {
    let params_str = func
        .params
        .iter()
        .map(|p| {
            if let TypeRef::Named(n) = &p.ty {
                if opaque_types.contains(n) {
                    return format!("{}: {}", p.name, handle_type(p, n));
                }
                // A mirrored struct can decode a native map/`%Struct{}` (including a partial one,
                // with `nil` fields standing in for absent keys), so its `bytes` fields stay
                // binaries. A type with no mirror-side `from_term` keeps the JSON fallback.
                if default_types.contains(n) {
                    return if term_decoded_types.contains(n) {
                        format!("{}: rustler::Term", p.name)
                    } else {
                        format!("{}: Option<String>", p.name)
                    };
                }
                if p.optional {
                    return format!("{}: Option<{}>", p.name, n);
                }
            }
            if let TypeRef::Vec(inner) = &p.ty
                && let TypeRef::Named(inner_name) = inner.as_ref()
                && !opaque_types.contains(inner_name.as_str())
            {
                return if term_decoded_types.contains(inner_name) {
                    format!("{}: rustler::Term", p.name)
                } else {
                    format!("{}: Option<String>", p.name)
                };
            }
            if matches!(&p.ty, TypeRef::Bytes) {
                return if p.optional {
                    format!("{}: Option<rustler::Binary>", p.name)
                } else {
                    format!("{}: rustler::Binary", p.name)
                };
            }
            let mapped = mapper.map_type(&p.ty);
            if p.optional {
                format!("{}: Option<{}>", p.name, mapped)
            } else {
                format!("{}: {}", p.name, mapped)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");

    let return_type =
        crate::backends::rustler::gen_bindings::helpers::map_return_type(&func.return_type, mapper, opaque_types);
    let has_default_params = func
        .params
        .iter()
        .any(|p| matches!(&p.ty, TypeRef::Named(n) if default_types.contains(n)));

    let has_batch_vec_params = func.params.iter().any(|p| {
        if let TypeRef::Vec(inner) = &p.ty
            && let TypeRef::Named(inner_name) = inner.as_ref()
        {
            return !opaque_types.contains(inner_name.as_str());
        }
        false
    });

    // `can_auto_delegate_function` disqualifies any required (non-`Option`) non-opaque `&Named`
    // param via `is_named_ref_param` — sound in general, since most backends' call-arg builders
    // only know how to `.into()` an *owned* value. This generator is not most backends: the
    // call-args closure below already converts that exact shape (`&{name}.clone().into()`), which
    // type-checks because every non-opaque Named binding type derives `Clone` (see
    // gen_bindings/types.rs) and relies on the same `From<BindingType> for CoreType` conversion the
    // non-ref `.into()` arm already uses. Recognize that case here so such functions delegate
    // instead of falling through to `gen_rustler_unimplemented_body`, which — for a non-fallible
    // return like a bare `f64` — emits `compile_error!` into the consumer's default build path.
    // Optional `&Named` params and `Vec<&Named>`/`Vec<&str>` params are left excluded: this
    // generator has no exercised call-site for those shapes, so a false positive here would trade
    // one compile break for a less obvious one. ~keep
    let can_delegate_with_required_named_ref_params = !func.sanitized
        && func.params.iter().all(|p| {
            !p.sanitized
                && shared::is_delegatable_param(&p.ty, opaque_types)
                && (!shared::is_named_ref_param_pub(p, opaque_types)
                    || (!p.optional && matches!(&p.ty, TypeRef::Named(name) if !opaque_types.contains(name.as_str()))))
        })
        && shared::is_delegatable_return(&func.return_type);
    let can_delegate = shared::can_auto_delegate_function(func, opaque_types)
        || has_default_params
        || has_batch_vec_params
        || can_delegate_with_required_named_ref_params
        || crate::backends::rustler::gen_bindings::public_api_args::function_delegates_with_string_slices(
            func,
            opaque_types,
        );
    let deserialization_introduces_result =
        crate::backends::rustler::gen_bindings::public_api_args::function_deserialization_introduces_result(
            func,
            opaque_types,
            default_types,
        );
    let return_annotation = mapper.wrap_nif_return(
        &return_type,
        func.error_type.is_some() || deserialization_introduces_result,
    );

    let body = if can_delegate {
        let mut deser_lines: Vec<String> = Vec::new();
        let call_args: Vec<String> = func
            .params
            .iter()
            .map(|p| {
                if let TypeRef::Named(n) = &p.ty
                    && default_types.contains(n) {
                        let core_ty = resolve_core_type_path(n, types_by_name, core_import);
                        if term_decoded_types.contains(n) {
                            deser_lines.push(render_term_deser_line(&p.name, n, &core_ty, &func.name));
                        } else {
                            deser_lines.push(render_fallible_deser_line(
                                &p.name,
                                &format!("{}_core", p.name),
                                &core_ty,
                                true,
                                &func.name,
                            ));
                        }
                        if p.optional {
                            return format!("{}_core", p.name);
                        } else if p.is_ref && p.is_mut {
                            let mut_name = format!("{}_mut", p.name);
                            deser_lines.push(format!("let mut {mut_name} = {}_core.unwrap_or_default();", p.name));
                            return format!("&mut {mut_name}");
                        } else if p.is_ref {
                            return format!("{}_core.as_ref().unwrap_or(&Default::default())", p.name);
                        } else {
                            return format!("{}_core.unwrap_or_default()", p.name);
                        }
                    }
                if let TypeRef::Vec(inner) = &p.ty
                    && let TypeRef::Named(inner_name) = inner.as_ref()
                        && !opaque_types.contains(inner_name.as_str()) {
                            deser_lines.extend(vec_deser_lines(
                                p,
                                inner_name,
                                term_decoded_types.contains(inner_name),
                                core_import,
                                &func.name,
                                types_by_name,
                            ));
                            return if p.is_ref && p.is_mut {
                                format!("&mut {}_core", p.name)
                            } else if p.is_ref {
                                format!("&{}_core", p.name)
                            } else {
                                format!("{}_core", p.name)
                            };
                        }
                if let TypeRef::Map(_, _) = &p.ty
                    && p.map_is_ahash && p.map_key_is_cow {
                        let bound_name = format!("__{}_ahash", p.name);
                        deser_lines.push(format!(
                            "let {bound_name} = {}.map(|m| m.into_iter().map(|(k, v)| (std::borrow::Cow::Owned(k), serde_json::Value::String(v))).collect::<ahash::AHashMap<std::borrow::Cow<'static, str>, serde_json::Value>>());",
                            p.name
                        ));
                        return if p.optional && p.is_ref {
                            format!("{bound_name}.as_ref()")
                        } else if p.is_ref {
                            format!("{bound_name}.as_ref().unwrap()")
                        } else {
                            bound_name
                        };
                    }
                match &p.ty {
                    TypeRef::Named(name) if opaque_types.contains(name.as_str()) => {
                        opaque_argument(p)
                    }
                    TypeRef::Named(_) => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.as_ref().map(Into::into)", p.name)
                            } else {
                                format!("{}.map(Into::into)", p.name)
                            }
                        } else if p.is_ref {
                            format!("&{}.clone().into()", p.name)
                        } else {
                            format!("{}.into()", p.name)
                        }
                    }
                    TypeRef::String | TypeRef::Char if p.optional && p.is_ref => {
                        format!("{}.as_deref()", p.name)
                    }
                    TypeRef::String | TypeRef::Char if p.optional && p.core_wrapper == CoreWrapper::Cow => {
                        format!("{}.map(std::borrow::Cow::Owned)", p.name)
                    }
                    TypeRef::String | TypeRef::Char if p.optional => {
                        p.name.to_string()
                    }
                    TypeRef::String | TypeRef::Char if p.is_ref => {
                        format!("&{}", p.name)
                    }
                    TypeRef::String | TypeRef::Char if p.core_wrapper == CoreWrapper::Cow => {
                        format!("{}.into()", p.name)
                    }
                    TypeRef::String | TypeRef::Char => {
                        p.name.clone()
                    }
                    TypeRef::Path => {
                        if p.optional && p.is_ref {
                            format!("{}.as_deref().map(std::path::Path::new)", p.name)
                        } else if p.optional {
                            format!("{}.map(std::path::PathBuf::from)", p.name)
                        } else if p.is_ref {
                            format!("&std::path::PathBuf::from({})", p.name)
                        } else {
                            format!("std::path::PathBuf::from({})", p.name)
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => core_bytes_argument(p),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.map(|b| b.as_slice())", p.name)
                            } else {
                                format!("{}.map(|b| b.as_slice().to_vec())", p.name)
                            }
                        } else if p.is_ref {
                            format!("{}.as_slice()", p.name)
                        } else {
                            format!("{}.as_slice().to_vec()", p.name)
                        }
                    }
                    TypeRef::Json => {
                        if p.optional {
                            deser_lines.push(render_fallible_deser_line(
                                &p.name,
                                &format!("{}_json", p.name),
                                "serde_json::Value",
                                true,
                                &func.name,
                            ));
                            format!("{}_json", p.name)
                        } else {
                            deser_lines.push(render_fallible_deser_line(
                                &p.name,
                                &format!("{}_json", p.name),
                                "serde_json::Value",
                                false,
                                &func.name,
                            ));
                            format!("{}_json", p.name)
                        }
                    }
                    TypeRef::Duration => format!("std::time::Duration::from_millis({})", p.name),
                    TypeRef::Vec(inner)
                        if p.is_ref
                            && !p.vec_inner_is_ref
                            && matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) => {
                        if p.optional {
                            format!("{}.as_deref()", p.name)
                        } else {
                            format!("&{}", p.name)
                        }
                    }
                    TypeRef::Vec(inner)
                        if p.is_ref && matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) => {
                        if p.optional {
                            deser_lines.push(render_named_deser_line("vec_str_refs_optional.rs.jinja", &p.name));
                            format!("{}_refs.as_deref()", p.name)
                        } else {
                            deser_lines.push(render_named_deser_line("vec_str_refs_required.rs.jinja", &p.name));
                            format!("&{}_refs", p.name)
                        }
                    }
                    TypeRef::Vec(_) => {
                        if p.is_ref {
                            if p.optional {
                                format!("{}_core.as_ref().map(|v| v.as_slice()).unwrap_or(&[])", p.name)
                            } else {
                                format!("&{}_core", p.name)
                            }
                        } else {
                            p.name.to_string()
                        }
                    }
                    TypeRef::Map(_, _) if p.map_is_btree => {
                        if p.is_ref {
                            let bound_name = format!("__{}_btree", p.name);
                            deser_lines.push(format!(
                                "let {bound_name} = {}.into_iter().collect::<std::collections::BTreeMap<_, _>>();",
                                p.name
                            ));
                            format!("&{bound_name}")
                        } else {
                            format!("{}.into_iter().collect::<std::collections::BTreeMap<_, _>>()", p.name)
                        }
                    }
                    _ => p.name.clone(),
                }
            })
            .collect();

        let preamble = render_preamble(&deser_lines);

        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let core_call = format!("{core_fn_path}({})", call_args.join(", "));
        if func.error_type.is_some() {
            let wrap = gen_rustler_wrap_return(
                "result",
                &func.return_type,
                "",
                opaque_types,
                func.returns_ref,
                func.returns_cow,
            );
            render_result_body(&preamble, &core_call, &wrap)
        } else {
            let wrap = gen_rustler_wrap_return(
                &core_call,
                &func.return_type,
                "",
                opaque_types,
                func.returns_ref,
                func.returns_cow,
            );
            if deserialization_introduces_result {
                render_wrapped_body(&preamble, &render_ok_expression(&wrap))
            } else {
                render_wrapped_body(&preamble, &wrap)
            }
        }
    } else if !func.sanitized && func.error_type.is_some() {
        let mut deser_lines: Vec<String> = Vec::new();
        let call_args: Vec<String> = func
            .params
            .iter()
            .map(|p| {
                if let TypeRef::Named(n) = &p.ty {
                    if opaque_types.contains(n) {
                        return opaque_argument(p);
                    }
                    if default_types.contains(n) {
                        let core_ty = resolve_core_type_path(n, types_by_name, core_import);
                        deser_lines.push(render_fallible_deser_line(
                            &p.name,
                            &format!("{}_core", p.name),
                            &core_ty,
                            true,
                            &func.name,
                        ));
                        return if p.optional {
                            format!("{}_core", p.name)
                        } else if p.is_ref {
                            format!("{}_core.as_ref().unwrap_or(&Default::default())", p.name)
                        } else {
                            format!("{}_core.unwrap_or_default()", p.name)
                        };
                    }
                    let core_ty = resolve_core_type_path(n, types_by_name, core_import);
                    deser_lines.push(render_named_deser_line("named_param_to_json.rs.jinja", &p.name));
                    deser_lines.push(render_deser_line("named_param_from_json.rs.jinja", &p.name, &core_ty));
                    return if p.is_ref {
                        format!("&{}_core", p.name)
                    } else {
                        format!("{}_core", p.name)
                    };
                }
                match &p.ty {
                    TypeRef::String | TypeRef::Char if p.optional && p.is_ref => {
                        format!("{}.as_deref()", p.name)
                    }
                    TypeRef::String | TypeRef::Char if p.optional => p.name.to_string(),
                    TypeRef::String | TypeRef::Char if p.is_ref => format!("&{}", p.name),
                    TypeRef::String | TypeRef::Char => p.name.clone(),
                    TypeRef::Path => {
                        if p.is_ref {
                            format!("&std::path::PathBuf::from({})", p.name)
                        } else {
                            format!("std::path::PathBuf::from({})", p.name)
                        }
                    }
                    TypeRef::Bytes if p.core_wrapper == CoreWrapper::Bytes => core_bytes_argument(p),
                    TypeRef::Bytes => {
                        if p.optional {
                            if p.is_ref {
                                format!("{}.map(|b| b.as_slice())", p.name)
                            } else {
                                format!("{}.map(|b| b.as_slice().to_vec())", p.name)
                            }
                        } else if p.is_ref {
                            format!("{}.as_slice()", p.name)
                        } else {
                            format!("{}.as_slice().to_vec()", p.name)
                        }
                    }
                    TypeRef::Json => {
                        if p.optional {
                            deser_lines.push(format!(
                                "let {}_json: Option<serde_json::Value> = {}.map(|s| serde_json::from_str(&s)).transpose().map_err(|e| e.to_string())?;",
                                p.name, p.name
                            ));
                            format!("{}_json", p.name)
                        } else {
                            deser_lines.push(format!(
                                "let {}_json: serde_json::Value = serde_json::from_str(&{}).map_err(|e| e.to_string())?;",
                                p.name, p.name
                            ));
                            format!("{}_json", p.name)
                        }
                    }
                    TypeRef::Duration => format!("std::time::Duration::from_millis({})", p.name),
                    TypeRef::Vec(inner)
                        if p.is_ref
                            && !p.vec_inner_is_ref
                            && matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) => {
                        if p.optional {
                            format!("{}.as_deref()", p.name)
                        } else {
                            format!("&{}", p.name)
                        }
                    }
                    TypeRef::Vec(inner)
                        if p.is_ref && matches!(inner.as_ref(), TypeRef::String | TypeRef::Char) => {
                        if p.optional {
                            deser_lines.push(render_named_deser_line("vec_str_refs_optional.rs.jinja", &p.name));
                            format!("{}_refs.as_deref()", p.name)
                        } else {
                            deser_lines.push(render_named_deser_line("vec_str_refs_required.rs.jinja", &p.name));
                            format!("&{}_refs", p.name)
                        }
                    }
                    TypeRef::Vec(_) => {
                        if p.is_ref {
                            format!("&{}", p.name)
                        } else {
                            p.name.to_string()
                        }
                    }
                    TypeRef::Map(_, _) if p.map_is_btree => {
                        if p.is_ref {
                            let bound_name = format!("__{}_btree", p.name);
                            deser_lines.push(format!(
                                "let {bound_name} = {}.into_iter().collect::<std::collections::BTreeMap<_, _>>();",
                                p.name
                            ));
                            format!("&{bound_name}")
                        } else {
                            format!("{}.into_iter().collect::<std::collections::BTreeMap<_, _>>()", p.name)
                        }
                    }
                    _ => p.name.clone(),
                }
            })
            .collect();

        let preamble = render_preamble(&deser_lines);

        let core_fn_path = {
            let path = func.rust_path.replace('-', "_");
            if path.starts_with(core_import) {
                path
            } else {
                format!("{core_import}::{}", func.name)
            }
        };
        let core_call = format!("{core_fn_path}({})", call_args.join(", "));
        let wrap = gen_rustler_wrap_return(
            "result",
            &func.return_type,
            "",
            opaque_types,
            func.returns_ref,
            func.returns_cow,
        );
        render_result_body(&preamble, &core_call, &wrap)
    } else {
        // Locks the body's fallibility to the same expression as `return_annotation` above.
        // Vacuous today — `function_deserialization_introduces_result` is itself gated on
        // `can_delegate`, which is false on this branch — but the two must not drift: were
        // they to disagree, the NIF would be declared `-> Result<_, _>` while the body was
        // generated as infallible, putting `compile_error!` in the consumer's NIF crate for
        // a function that could have returned a plain `Err`. ~keep
        crate::backends::rustler::gen_bindings::helpers::gen_rustler_unimplemented_body(
            &func.return_type,
            &func.name,
            func.error_type.is_some() || deserialization_introduces_result,
        )
    };
    let mut out = String::new();
    doc_emission::emit_rustdoc(&mut out, &func.doc, "");
    // Branch 3 above is the only body with no call into the core crate.
    let calls_core = can_delegate || (!func.sanitized && func.error_type.is_some());
    let template_name = classify_free_nif(func, scheduler, calls_core).template();
    out.push_str(&template_env::render(
        template_name,
        crate::alef_context! {
            func_name => &func.name,
            params_str => &params_str,
            ret => &return_annotation,
            body => &body,
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::{SchedulerConfig, gen_nif_function};
    use crate::backends::rustler::type_map::RustlerMapper;
    use crate::core::ir::{FunctionDef, ParamDef, PrimitiveType, TypeRef};
    use ahash::{AHashMap, AHashSet};

    fn required_named_ref_param(name: &str, type_name: &str) -> ParamDef {
        ParamDef {
            name: name.to_string(),
            ty: TypeRef::Named(type_name.to_string()),
            is_ref: true,
            ..ParamDef::default()
        }
    }

    fn set(names: &[&str]) -> AHashSet<String> {
        names.iter().map(|name| name.to_string()).collect()
    }

    fn render(
        func: &FunctionDef,
        cpu_bound: &AHashSet<String>,
        io_bound: &AHashSet<String>,
        normal: &AHashSet<String>,
    ) -> String {
        gen_nif_function(
            func,
            &RustlerMapper,
            &AHashSet::default(),
            &AHashSet::default(),
            &AHashSet::default(),
            "sample_crate",
            &SchedulerConfig {
                cpu_bound,
                io_bound,
                normal,
            },
            &AHashMap::default(),
        )
    }

    fn plain_nif(func: &FunctionDef) -> String {
        render(func, &set(&[]), &set(&[]), &set(&[]))
    }

    #[test]
    fn string_slice_arguments_preserve_core_element_ownership() {
        for with_default_config in [false, true] {
            for (optional, inner_is_ref, expected) in [
                (false, false, "&texts"),
                (false, true, "&texts_refs"),
                (true, false, "texts.as_deref()"),
                (true, true, "texts_refs.as_deref()"),
            ] {
                let mut params = vec![ParamDef {
                    name: "texts".to_string(),
                    ty: TypeRef::Vec(Box::new(TypeRef::String)),
                    is_ref: true,
                    optional,
                    vec_inner_is_ref: inner_is_ref,
                    ..ParamDef::default()
                }];
                let default_types = if with_default_config {
                    params.push(required_named_ref_param("config", "Options"));
                    set(&["Options"])
                } else {
                    set(&[])
                };
                let func = FunctionDef {
                    name: "consume".to_string(),
                    rust_path: "sample_crate::consume".to_string(),
                    params,
                    return_type: TypeRef::Primitive(PrimitiveType::F64),
                    error_type: Some("Error".to_string()),
                    ..FunctionDef::default()
                };
                let empty = set(&[]);
                let body = gen_nif_function(
                    &func,
                    &RustlerMapper,
                    &empty,
                    &default_types,
                    &empty,
                    "sample_crate",
                    &SchedulerConfig {
                        cpu_bound: &empty,
                        io_bound: &empty,
                        normal: &empty,
                    },
                    &AHashMap::default(),
                );
                let arguments = if with_default_config { "," } else { ")" };
                assert!(
                    body.contains(&format!("sample_crate::consume({expected}{arguments}")),
                    "{body}"
                );
                assert_eq!(body.contains("Vec<&str>"), inner_is_ref, "{body}");
            }
        }
    }

    /// Regression test for a shipped defect: a free function whose only non-delegatable params are
    /// required (non-`Option`) `&Named` non-opaque references, returning a bare non-fallible `f64`,
    /// used to fall through to `gen_rustler_unimplemented_body` and emit `compile_error!` into the
    /// consumer's default build path (`score_pair(query: &SampleVector, candidate:
    /// &SampleVector) -> f64`). It must now delegate to the real core call, since this
    /// generator's own call-arg closure already knows how to convert a required `&Named` param via
    /// `&{name}.clone().into()`.
    #[test]
    fn required_named_ref_params_with_bare_f64_return_delegate_instead_of_compile_error() {
        let func = FunctionDef {
            name: "score_pair".to_string(),
            rust_path: "sample_crate::vector_ops::score_pair".to_string(),
            params: vec![
                required_named_ref_param("query", "SampleVector"),
                required_named_ref_param("candidate", "SampleVector"),
            ],
            return_type: TypeRef::Primitive(PrimitiveType::F64),
            ..FunctionDef::default()
        };

        let body = plain_nif(&func);

        assert!(
            !body.contains("compile_error!"),
            "a required &Named param must not force compile_error! for a non-fallible return: {body}"
        );
        assert!(
            body.contains("vector_ops::score_pair(&query.clone().into(), &candidate.clone().into())"),
            "expected the function to delegate to the real core call, got: {body}"
        );
    }

    fn parses_config(config: &str) -> bool {
        config.contains("schedule = \"DirtyCpu\"")
    }

    /// A function that parses a config DTO or decodes a whole PDF can occupy a normal BEAM
    /// scheduler thread for far longer than a millisecond, so it defaults to a dirty scheduler.
    /// The opt-out list must win over that default. ~keep
    #[test]
    fn bytes_vec_of_named_and_config_params_default_to_the_dirty_scheduler() {
        let bytes = FunctionDef {
            name: "page_count".to_string(),
            rust_path: "sample_crate::page_count".to_string(),
            params: vec![ParamDef {
                name: "pdf".to_string(),
                ty: TypeRef::Bytes,
                is_ref: true,
                ..ParamDef::default()
            }],
            return_type: TypeRef::Primitive(PrimitiveType::U32),
            ..FunctionDef::default()
        };
        let cfg = FunctionDef {
            name: "extract".to_string(),
            rust_path: "sample_crate::extract".to_string(),
            params: vec![required_named_ref_param("options", "ExtractionOptions")],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let opt_out = FunctionDef {
            name: "cheap_lookup".to_string(),
            rust_path: "sample_crate::cheap_lookup".to_string(),
            params: vec![ParamDef {
                name: "key".to_string(),
                ty: TypeRef::Bytes,
                is_ref: true,
                ..ParamDef::default()
            }],
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };
        let normal = set(&["cheap_lookup"]);

        for func in [&bytes, &cfg] {
            let body = render(func, &set(&[]), &set(&[]), &set(&[]));
            assert!(
                parses_config(&body),
                "{} must default to the dirty scheduler, got: {body}",
                func.name
            );
        }

        let body = render(&opt_out, &set(&[]), &set(&[]), &normal);
        assert!(
            !parses_config(&body),
            "an explicit normal-scheduler opt-out must win, got: {body}"
        );
    }

    fn string_param(param_name: &str) -> ParamDef {
        ParamDef {
            name: param_name.to_string(),
            ty: TypeRef::String,
            ..ParamDef::default()
        }
    }

    /// Regression test for a shipped defect: `process(source, config)` in
    /// tree-sitter-language-pack takes only `String` parameters and parses a whole source file,
    /// yet it was emitted as a plain `#[rustler::nif]`. The parse then ran on a normal BEAM
    /// scheduler thread, and every process scheduled there waited for it. Parameter shape is not
    /// evidence that a free function is cheap. ~keep
    #[test]
    fn string_parameter_free_function_runs_on_the_dirty_cpu_scheduler() {
        let func = FunctionDef {
            name: "process".to_string(),
            rust_path: "sample_crate::process".to_string(),
            params: vec![string_param("source"), string_param("config")],
            return_type: TypeRef::String,
            error_type: Some("ProcessError".to_string()),
            ..FunctionDef::default()
        };

        let body = render(&func, &set(&[]), &set(&[]), &set(&[]));
        assert!(
            parses_config(&body),
            "a free function that parses a document must not run on a normal scheduler: {body}"
        );
    }

    /// `manifest_languages()` in the same crate takes no parameters and still reads and parses a
    /// manifest, so an empty signature must not be read as "nothing can go wrong here". ~keep
    #[test]
    fn zero_parameter_free_function_runs_on_the_dirty_cpu_scheduler() {
        let func = FunctionDef {
            name: "manifest_languages".to_string(),
            rust_path: "sample_crate::manifest_languages".to_string(),
            return_type: TypeRef::Vec(Box::new(TypeRef::String)),
            ..FunctionDef::default()
        };

        let body = render(&func, &set(&[]), &set(&[]), &set(&[]));
        assert!(
            parses_config(&body),
            "a zero-argument free function still calls into the core crate: {body}"
        );
    }

    /// A download blocks on the network without burning a CPU core, so it belongs on the IO pool:
    /// scheduling it on a dirty CPU thread would tie up a thread that other CPU-heavy NIFs need.
    #[test]
    fn io_bound_free_function_runs_on_the_dirty_io_scheduler() {
        let func = FunctionDef {
            name: "download_language".to_string(),
            rust_path: "sample_crate::download_language".to_string(),
            params: vec![string_param("name")],
            return_type: TypeRef::Bytes,
            ..FunctionDef::default()
        };

        let body = render(&func, &set(&[]), &set(&["download_language"]), &set(&[]));
        assert!(
            body.contains("#[rustler::nif(schedule = \"DirtyIo\")]"),
            "a download must run on the dirty IO scheduler, got: {body}"
        );
        assert!(
            !parses_config(&body),
            "the IO list must win over the default CPU-bound choice, got: {body}"
        );
    }

    /// A cheap accessor the user has identified as trivial stays on a normal scheduler; the
    /// explicit opt-out outranks every default.
    #[test]
    fn trivial_accessor_in_the_normal_list_stays_on_the_normal_scheduler() {
        let func = FunctionDef {
            name: "version".to_string(),
            rust_path: "sample_crate::version".to_string(),
            return_type: TypeRef::String,
            ..FunctionDef::default()
        };

        let body = render(&func, &set(&[]), &set(&[]), &set(&["version"]));
        assert!(
            !body.contains("schedule"),
            "an explicitly trivial accessor must stay on the normal scheduler, got: {body}"
        );
    }

    /// A function the generator reduces to a constant or a compile error never calls into the core
    /// crate, so it holds a scheduler thread for no longer than the NIF boundary itself costs.
    #[test]
    fn free_function_without_a_core_call_stays_on_the_normal_scheduler() {
        let func = FunctionDef {
            name: "unsupported".to_string(),
            rust_path: "sample_crate::unsupported".to_string(),
            params: vec![required_named_ref_param("input", "UnsupportedOptions")],
            return_type: TypeRef::String,
            sanitized: true,
            ..FunctionDef::default()
        };

        let body = render(&func, &set(&[]), &set(&[]), &set(&[]));
        assert!(
            !body.contains("schedule"),
            "a body with no core call cannot occupy a scheduler thread: {body}"
        );
    }
}
