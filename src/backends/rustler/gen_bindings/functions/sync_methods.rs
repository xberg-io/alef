use super::args::gen_rustler_method_call_args;
use super::args::handle_type;
use super::default_deserialization::{
    build_default_deser_preamble, render_fallible_deser_line, render_json_string_param, render_ok_expression,
};
use super::shared::{
    render_method_call, render_method_call_with_preamble, render_preamble, render_result_body, render_wrapped_body,
    resolve_core_type_path,
};
use crate::backends::rustler::gen_bindings::types::gen_rustler_wrap_return;
use crate::backends::rustler::template_env;
use crate::backends::rustler::type_map::RustlerMapper;
use crate::codegen::doc_emission;
use crate::codegen::shared;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

/// Generate a Rustler NIF method for a struct using the shared TypeMapper.
#[allow(clippy::too_many_arguments)]
pub(in crate::backends::rustler::gen_bindings) fn gen_nif_method(
    struct_name: &str,
    core_path: &str,
    method: &MethodDef,
    mapper: &RustlerMapper,
    is_opaque: bool,
    opaque_types: &AHashSet<String>,
    default_types: &AHashSet<String>,
    term_decoded_types: &AHashSet<String>,
    core_import: &str,
    adapter_bodies: &crate::adapters::AdapterBodies,
    types_by_name: &AHashMap<&str, &TypeDef>,
    scheduler: &super::sync_functions::SchedulerConfig<'_>,
) -> String {
    let method_fn_name = format!("{}_{}", struct_name.to_lowercase(), method.name);
    let adapter_key = format!("{struct_name}.{}", method.name);

    // A non-opaque receiver whose type carries un-representable `Default` values (see
    // `default_types`) cannot be decoded directly from the Elixir term: fields such as
    // `NgramRange` render to `nil` in the generated struct because alef cannot spell their
    // real Rust default, and the direct `NifMap`/`NifStruct` decode has no `#[serde(default)]`
    // fallback to absorb that `nil`. Scoped to `error_type.is_some()` methods only (`validate`
    // and its siblings) so the return type is already `Result<_, _>` and this never turns an
    // infallible NIF (e.g. `needs_image_data() -> bool`) into a fallible one. ~keep
    let receiver_is_default_type =
        !is_opaque && method.receiver.is_some() && default_types.contains(struct_name) && method.error_type.is_some();

    let mut params = if method.receiver.is_some() {
        if is_opaque {
            vec![format!("resource: rustler::ResourceArc<{}>", struct_name)]
        } else if receiver_is_default_type {
            vec!["obj: String".to_string()]
        } else {
            vec![format!("obj: {}", struct_name)]
        }
    } else {
        vec![]
    };

    for p in &method.params {
        if let TypeRef::Vec(inner) = &p.ty
            && let TypeRef::Named(name) = inner.as_ref()
            && !opaque_types.contains(name)
        {
            params.push(if term_decoded_types.contains(name) {
                format!("{}: rustler::Term", p.name)
            } else {
                render_json_string_param(&p.name)
            });
            continue;
        }
        if let TypeRef::Named(n) = &p.ty {
            if opaque_types.contains(n) {
                params.push(format!("{}: {}", p.name, handle_type(p, n)));
                continue;
            }
            // work — serde_json::from_str respects #[serde(default)]. Mirrors the
            if default_types.contains(n) {
                params.push(if term_decoded_types.contains(n) {
                    format!("{}: rustler::Term", p.name)
                } else {
                    format!("{}: Option<String>", p.name)
                });
                continue;
            }
            if p.optional {
                params.push(format!("{}: Option<{}>", p.name, n));
                continue;
            }
        }
        let param_type = mapper.map_type(&p.ty);
        if p.optional {
            params.push(format!("{}: Option<{}>", p.name, param_type));
        } else {
            params.push(format!("{}: {}", p.name, param_type));
        }
    }

    let return_type =
        crate::backends::rustler::gen_bindings::helpers::map_return_type(&method.return_type, mapper, opaque_types);
    let has_default_params = method
        .params
        .iter()
        .any(|p| matches!(&p.ty, TypeRef::Named(n) if default_types.contains(n)));
    let can_delegate_refmut_opaque = is_opaque
        && matches!(method.receiver, Some(ReceiverKind::RefMut))
        && method.trait_source.is_none()
        && !method.sanitized
        && method.params.iter().all(|p| {
            !p.sanitized
                && shared::is_delegatable_param(&p.ty, opaque_types)
                && !shared::is_named_ref_param_pub(p, opaque_types)
        })
        && shared::is_delegatable_return(&method.return_type);
    // A configured adapter body outranks delegation by borrow. ~keep
    let can_delegate_by_borrow = !adapter_bodies.contains_key(&format!("{struct_name}.{}", method.name))
        && crate::backends::rustler::gen_bindings::public_api_args::method_delegates_by_borrow(
            method,
            is_opaque,
            opaque_types,
        );
    let can_delegate = shared::can_auto_delegate(method, opaque_types)
        || has_default_params
        || can_delegate_refmut_opaque
        || can_delegate_by_borrow;
    let deserialization_introduces_result =
        crate::backends::rustler::gen_bindings::public_api_args::method_deserialization_introduces_result(
            method,
            is_opaque,
            opaque_types,
            default_types,
        );
    let return_annotation = mapper.wrap_nif_return(
        &return_type,
        method.error_type.is_some() || deserialization_introduces_result,
    );

    let param_deser_preamble = build_default_deser_preamble(
        &method.params,
        opaque_types,
        default_types,
        term_decoded_types,
        core_import,
        &method_fn_name,
        types_by_name,
    );
    let deser_preamble = if receiver_is_default_type {
        let receiver_line = render_fallible_deser_line("obj", "obj", core_path, false, &method_fn_name);
        format!("{}{}", render_preamble(&[receiver_line]), param_deser_preamble)
    } else {
        param_deser_preamble
    };

    let body = if can_delegate {
        let call_args = gen_rustler_method_call_args(&method.params, opaque_types, default_types);
        let core_call = if let (true, Some(receiver)) = (is_opaque, method.receiver.as_ref()) {
            match receiver {
                ReceiverKind::Ref => format!(
                    "resource.inner.read().unwrap_or_else(|e| e.into_inner()).{}({})",
                    method.name, call_args
                ),
                ReceiverKind::RefMut => {
                    format!(
                        "resource.inner.write().unwrap_or_else(|e| e.into_inner()).{}({})",
                        method.name, call_args
                    )
                }
                ReceiverKind::Owned => {
                    format!(
                        "resource.inner.read().unwrap_or_else(|e| e.into_inner()).clone().{}({})",
                        method.name, call_args
                    )
                }
            }
        } else if is_opaque {
            render_method_call("rust_method_static_call.rs.jinja", core_path, &method.name, &call_args)
        } else if method.receiver.is_some() {
            // `receiver_is_default_type` already decoded `obj` into the core type via serde_json,
            // so the usual `Core::from(obj)` bridge would be a same-type conversion that
            // `clippy::useless_conversion` rejects in the generated crate. Every other receiver
            // arrives as the binding struct and still needs the conversion. ~keep
            let instance_call_template = if receiver_is_default_type {
                "rust_method_decoded_receiver_call.rs.jinja"
            } else {
                "rust_method_instance_call.rs.jinja"
            };
            render_method_call(instance_call_template, core_path, &method.name, &call_args)
        } else {
            let named_params: Vec<&ParamDef> = method
                .params
                .iter()
                // A borrowed argument converts in place, so binding it first would move the value. ~keep
                .filter(|p| !p.is_ref && matches!(&p.ty, TypeRef::Named(n) if !opaque_types.contains(n.as_str()) && !default_types.contains(n.as_str())))
                .collect();
            if named_params.is_empty() {
                render_method_call("rust_method_static_call.rs.jinja", core_path, &method.name, &call_args)
            } else {
                let mut preamble = String::new();
                let mut resolved_args = call_args.clone();
                for p in named_params {
                    if let TypeRef::Named(type_name) = &p.ty {
                        let core_var = format!("{}_core", p.name);
                        let core_type = resolve_core_type_path(type_name, types_by_name, core_import);
                        let src = if p.optional {
                            format!("{}.map(Into::into)", p.name)
                        } else {
                            format!("{}.into()", p.name)
                        };
                        preamble.push_str(&template_env::render(
                            "rust_let_binding.jinja",
                            crate::alef_context! {
                                var_name => &core_var,
                                var_type => &core_type,
                                expr => &src,
                            },
                        ));
                        if p.optional {
                            resolved_args = resolved_args.replace(&format!("{}.map(Into::into)", p.name), &core_var);
                        } else {
                            resolved_args = resolved_args.replace(&format!("{}.into()", p.name), &core_var);
                        }
                    }
                }
                render_method_call_with_preamble(&preamble, core_path, &method.name, &resolved_args)
            }
        };
        let return_was_sanitized = method.sanitized && matches!(&method.return_type, TypeRef::String);
        if method.error_type.is_some() {
            let wrap = if return_was_sanitized {
                "serde_json::to_string(&result).map_err(|e| e.to_string())?".to_string()
            } else {
                gen_rustler_wrap_return(
                    &crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                        "result",
                        &method.return_newtype_wrapper,
                    ),
                    &method.return_type,
                    struct_name,
                    opaque_types,
                    method.returns_ref,
                    method.returns_cow,
                )
            };
            render_result_body(&deser_preamble, &core_call, &wrap)
        } else {
            let inner = if return_was_sanitized {
                format!("serde_json::to_string(&{core_call}).unwrap_or_default()")
            } else {
                gen_rustler_wrap_return(
                    &crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                        &core_call,
                        &method.return_newtype_wrapper,
                    ),
                    &method.return_type,
                    struct_name,
                    opaque_types,
                    method.returns_ref,
                    method.returns_cow,
                )
            };
            if deser_preamble.is_empty() {
                inner
            } else {
                render_wrapped_body(&deser_preamble, &render_ok_expression(&inner))
            }
        }
    } else {
        if let Some(body) = adapter_bodies.get(&adapter_key) {
            body.clone()
        } else {
            // Locks the body's fallibility to the same expression as `return_annotation` above.
            // Vacuous today — `method_deserialization_introduces_result` is itself gated on
            // `can_delegate`, which is false on this branch — but the two must not drift: were
            // they to disagree, the NIF would be declared `-> Result<_, _>` while the body was
            // generated as infallible, putting `compile_error!` in the consumer's NIF crate for
            // a method that could have returned a plain `Err`. ~keep
            crate::backends::rustler::gen_bindings::helpers::gen_rustler_unimplemented_body(
                &method.return_type,
                &method_fn_name,
                method.error_type.is_some() || deserialization_introduces_result,
            )
        }
    };
    let mut out = String::new();
    doc_emission::emit_rustdoc(&mut out, &method.doc, "");
    // An opaque method is a call on a live resource (a parser, a client, a crawler). A non-opaque
    // method still runs a method on a deserialized core value, and the generator cannot see the
    // body: `CrawlConfig::validate` walks ~20 checks and compiles user-supplied path regexes. Both
    // delegate into the core crate, so both default to the dirty CPU scheduler; only a body with
    // no core call stays plain. `[crates.elixir] normal_scheduler_functions` is the explicit
    // opt-out for a genuinely cheap accessor. ~keep
    let calls_core = is_opaque || can_delegate || adapter_bodies.contains_key(&adapter_key);
    let template_name = super::sync_functions::classify_nif(&method_fn_name, scheduler, calls_core).template();
    out.push_str(&template_env::render(
        template_name,
        crate::alef_context! {
            func_name => &method_fn_name,
            params_str => &params.join(", "),
            ret => &return_annotation,
            body => &body,
        },
    ));
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_method() -> MethodDef {
        MethodDef {
            name: "process".to_string(),
            receiver: Some(ReceiverKind::Ref),
            return_type: TypeRef::String,
            ..Default::default()
        }
    }

    fn scheduler<'a>(
        cpu: &'a AHashSet<String>,
        io: &'a AHashSet<String>,
        normal: &'a AHashSet<String>,
    ) -> super::super::sync_functions::SchedulerConfig<'a> {
        super::super::sync_functions::SchedulerConfig {
            cpu_bound: cpu,
            io_bound: io,
            normal,
        }
    }

    fn names(values: &[&str]) -> AHashSet<String> {
        values.iter().map(|value| value.to_string()).collect()
    }

    fn render(
        method: &MethodDef,
        is_opaque: bool,
        scheduler: &super::super::sync_functions::SchedulerConfig<'_>,
    ) -> String {
        let types: AHashMap<&str, &TypeDef> = AHashMap::new();
        gen_nif_method(
            "Pack",
            "sample_core::Pack",
            method,
            &RustlerMapper,
            is_opaque,
            &AHashSet::new(),
            &AHashSet::new(),
            &AHashSet::new(),
            "sample_core",
            &Default::default(),
            &types,
            scheduler,
        )
    }

    fn render_default(method: &MethodDef, is_opaque: bool) -> String {
        let empty = AHashSet::new();
        let scheduler = scheduler(&empty, &empty, &empty);
        render(method, is_opaque, &scheduler)
    }

    #[test]
    fn opaque_sync_method_runs_on_the_dirty_cpu_scheduler() {
        let output = render_default(&sample_method(), true);
        assert!(
            output.contains("schedule = \"DirtyCpu\""),
            "an opaque method can outlive a scheduler slice and must not block one:\n{output}"
        );
    }

    /// `CrawlConfig::validate` is a non-opaque method on a deserialized value, but it walks ~20
    /// checks and compiles user-supplied path regexes. A method that delegates into the core crate
    /// is core work of the same order as a delegated free function, so it must not share a normal
    /// scheduler thread with every process scheduled there.
    #[test]
    fn non_opaque_delegating_method_runs_on_the_dirty_cpu_scheduler() {
        let output = render_default(&sample_method(), false);
        assert!(
            output.contains("schedule = \"DirtyCpu\""),
            "a value method that calls into the core must not block a normal scheduler:\n{output}"
        );
    }

    /// The default above only covers a body that actually delegates. A method the generator could
    /// not delegate has no core call and cannot hold the thread past the NIF boundary itself.
    #[test]
    fn non_opaque_method_with_no_core_call_stays_on_the_normal_scheduler() {
        let mut method = sample_method();
        method.sanitized = true;
        let output = render_default(&method, false);
        assert!(
            !output.contains("schedule = \"DirtyCpu\""),
            "a body with no core call must not pay for a dirty scheduler:\n{output}"
        );
    }

    /// The explicit list is the opt-out for a genuinely cheap accessor, and it must apply to the
    /// NIF name a consumer lists (`pack_process`), the same key the free-function default uses.
    #[test]
    fn normal_scheduler_functions_keeps_a_named_delegating_method_plain() {
        let empty = AHashSet::new();
        let normal = names(&["pack_process"]);
        let scheduler = scheduler(&empty, &empty, &normal);
        let output = render(&sample_method(), false, &scheduler);
        assert!(
            !output.contains("schedule = \"DirtyCpu\""),
            "an explicit normal-scheduler entry must beat the delegating default:\n{output}"
        );
    }
}
