//! Instance methods of opaque Magnus classes, split out of the class generators.

use super::{build_method_preamble, value_method_arguments};
use crate::backends::magnus::gen_bindings::functions::{ASYNC_RETURN_IS_FALLIBLE, gen_magnus_unimplemented_body};
use crate::backends::magnus::gen_bindings::required_params::require_promoted;
use crate::backends::magnus::trait_bridge::method_params::{self, BridgedTraits};
use crate::backends::magnus::type_map::MagnusMapper;
use crate::codegen::generators;
use crate::codegen::shared::function_params;
use crate::codegen::type_mapper::TypeMapper;
use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
use ahash::AHashSet;

/// The statements an opaque method converts its parameters with, and the arguments it passes on. A
/// list of structs or enums is converted element by element, as for a value method.
fn opaque_method_arguments(method: &MethodDef, opaque_types: &AHashSet<String>, core_import: &str) -> (String, String) {
    if method.params.iter().any(generators::is_named_list) {
        return value_method_arguments(method, opaque_types, core_import);
    }
    let preamble = build_method_preamble(&method.params, opaque_types, core_import);
    let call_args = if preamble.is_empty() {
        generators::gen_call_args_no_promote(&method.params, opaque_types)
    } else {
        crate::codegen::str_slices::lend_optional_bindings(
            generators::gen_call_args_with_let_bindings_json_str_no_promote(&method.params, opaque_types),
            &method.params,
            opaque_types,
        )
    };
    (preamble, call_args)
}

/// Generate an opaque sync instance method for Magnus (delegates to self.inner).
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_opaque_instance_method(
    typ: &TypeDef,
    method: &MethodDef,
    mapper: &MagnusMapper,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    needs_mutex: bool,
    busy_types: &AHashSet<String>,
    traits: &BridgedTraits,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| method_params::param_type(ty, traits));
    let wrapped = method_params::wrap_params(method, traits);
    let bridgeable = wrapped.is_some();
    let (call_params, bridges) = wrapped.unwrap_or_else(|| (method.params.clone(), String::new()));
    let method = &MethodDef {
        params: call_params,
        ..method.clone()
    };
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let mut return_annotation = mapper.wrap_return(&return_type, method.error_type.is_some());

    let is_ref_mut_receiver = matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut));
    let can_delegate = bridgeable
        && !method.sanitized
        && (!is_ref_mut_receiver || needs_mutex)
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && shared::is_delegatable_param(&p.ty, opaque_types))
        && shared::is_delegatable_return(&method.return_type);

    let mut same_object = String::new();
    let body = if can_delegate {
        let (preamble, call_args) = opaque_method_arguments(method, opaque_types, core_import);
        let refs_preamble = preamble;
        let is_owned_receiver = matches!(method.receiver, Some(ReceiverKind::Owned));
        let has_mut_methods = typ
            .methods
            .iter()
            .any(|m| matches!(m.receiver.as_ref(), Some(ReceiverKind::RefMut)));
        // The detached closure must own its receiver: `&self` cannot hand the `Arc` field to a
        // `move` closure, so bind it first and let the call borrow that local. A borrowed return
        // cannot cross the closure boundary, so it keeps the GVL. ~keep
        let (receiver_setup, inner_access) = if is_owned_receiver && has_mut_methods {
            (
                "let inner = std::sync::Arc::clone(&self.inner);\n        ",
                "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()",
            )
        } else if is_owned_receiver {
            ("let inner = self.inner.as_ref().clone();\n        ", "inner")
        } else if has_mut_methods {
            (
                "let inner = std::sync::Arc::clone(&self.inner);\n        ",
                "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)",
            )
        } else {
            ("let inner = std::sync::Arc::clone(&self.inner);\n        ", "inner")
        };
        // A call keeps the lock across its host callbacks, so a synchronous method called from one
        // raises instead of waiting: waiting there never ends. ~keep
        let raises_when_busy = has_mut_methods && busy_types.contains(&typ.name);
        let inner_access = if raises_when_busy && is_owned_receiver {
            "alef_magnus_lock(&inner)?.clone()"
        } else if raises_when_busy {
            "alef_magnus_lock(&inner)?"
        } else {
            inner_access
        };
        let core_call = format!("{inner_access}.{}({})", method.name, call_args);
        let wrap = |expr: &str| {
            super::super::method_result_wrap::method_bytes_result(method, expr).unwrap_or_else(|| {
                generators::wrap_return_with_mutex_mapped(
                    &crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                        expr,
                        &method.return_newtype_wrapper,
                    ),
                    &method.return_type,
                    type_name,
                    opaque_types,
                    mutex_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                    mapper,
                )
            })
        };
        // A borrowed return is converted where it is borrowed: the locks it borrows from drop with the
        // statement or block that takes them. ~keep
        let borrows = method.returns_ref || method.returns_cow;
        let core_call = match (borrows, method.error_type.is_some()) {
            (false, _) => core_call,
            (true, true) => format!("{core_call}.map(|result| {})", wrap("result")),
            (true, false) => wrap(&core_call),
        };
        let receiver = (has_mut_methods && !is_owned_receiver).then_some((typ.name.as_str(), is_ref_mut_receiver));
        let core_call = crate::codegen::handle_locks::locked_call_refusing(
            core_call,
            &method.params,
            mutex_types,
            receiver,
            Some((crate::codegen::handle_locks::Busy::Ruby, busy_types)),
        );
        if is_ref_mut_receiver && core_call.contains("alef_lock_each") {
            same_object = crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                &typ.name,
                "&self.inner",
                |message| {
                    format!(
                        "magnus::Error::new(magnus::Ruby::get().expect(\"a Ruby thread\").exception_runtime_error(), \"{message}\")"
                    )
                },
            );
        }
        // A refused lock ends the closure with `None`, so it raises with the GVL held again.
        let refusable = core_call.contains('?');
        let core_call = if method.returns_ref || method.returns_cow {
            crate::codegen::handle_locks::raise_busy_ruby(&core_call)
        } else if refusable {
            format!("alef_magnus_run_without_gvl(move || Some({core_call})).ok_or_else(alef_magnus_busy)?")
        } else {
            format!("alef_magnus_run_without_gvl(move || {core_call})")
        };
        let preamble = format!("{bridges}{refs_preamble}{receiver_setup}");
        if method.error_type.is_some() {
            if matches!(method.return_type, TypeRef::Unit) {
                format!("{preamble}{core_call}.map_err(alef_magnus_err)?;\n        Ok(())")
            } else {
                let value = if borrows { "result".to_string() } else { wrap("result") };
                format!("{preamble}let result = {core_call}.map_err(alef_magnus_err)?;\n        Ok({value})")
            }
        } else if borrows {
            format!("{preamble}{core_call}")
        } else if let Some(bytes) =
            super::super::method_result_wrap::method_bytes_result(method, &format!("({core_call})"))
        {
            format!("{preamble}{bytes}")
        } else {
            format!("{preamble}{}", wrap(&core_call))
        }
    } else {
        gen_magnus_unimplemented_body(&method.return_type, &method.name, method.error_type.is_some())
    };
    // A body that borrows through `?`, refuses its arguments or builds a bridge must return a `Result` even when the
    // core call cannot fail.
    let require = if can_delegate {
        require_promoted(&method.params, |_| false)
    } else {
        String::new()
    };
    let refuses =
        body.contains("alef_magnus_busy") || !same_object.is_empty() || !require.is_empty() || !bridges.is_empty();
    let body = if refuses && method.error_type.is_none() {
        return_annotation = mapper.wrap_return(&return_type, true);
        format!("{require}{same_object}Ok({{\n        {body}\n        }})")
    } else {
        format!("{require}{same_object}{body}")
    };
    let trait_allow = if generators::is_trait_method_name(&method.name) {
        "#[allow(clippy::should_implement_trait)]\n    "
    } else {
        ""
    };
    // A gated method keeps its gate: the scaffolded Ruby extension crate declares every referenced
    // cfg feature as a default-on passthrough (`scaffold::languages::ruby`), so `rustc` resolves
    // it, exactly as `prepend_cfg` already arranges for top-level functions. The matching
    // `define_method` statement in `functions::module_init` carries the identical gate — emitting
    // one without the other leaves `method!(Type::name, n)` naming a fn that was compiled out. ~keep
    let method_cfg = method.rust_cfg_attribute();
    format!(
        "{method_cfg}{trait_allow}fn {}(&self, {params}) -> {return_annotation} {{\n        \
         {body}\n    }}",
        method.name
    )
}

/// Generate an opaque async instance method for Magnus (block on runtime, delegates to self.inner).
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_opaque_async_instance_method(
    typ: &TypeDef,
    method: &MethodDef,
    mapper: &MagnusMapper,
    type_name: &str,
    opaque_types: &AHashSet<String>,
    mutex_types: &AHashSet<String>,
    core_import: &str,
    needs_mutex: bool,
    traits: &BridgedTraits,
) -> String {
    use crate::codegen::shared;
    let params = function_params(&method.params, &|ty| method_params::param_type(ty, traits));
    let wrapped = method_params::wrap_params(method, traits);
    let bridgeable = wrapped.is_some();
    let (call_params, bridges) = wrapped.unwrap_or_else(|| (method.params.clone(), String::new()));
    let method = &MethodDef {
        params: call_params,
        ..method.clone()
    };
    let return_type = crate::backends::magnus::type_map::exposed_type(&method.return_type);
    let return_annotation = mapper.wrap_return(&return_type, ASYNC_RETURN_IS_FALLIBLE);

    let is_ref_mut_receiver = matches!(method.receiver, Some(crate::core::ir::ReceiverKind::RefMut));
    let can_delegate = bridgeable
        && !method.sanitized
        && (!is_ref_mut_receiver || needs_mutex)
        && method
            .params
            .iter()
            .all(|p| !p.sanitized && shared::is_delegatable_param(&p.ty, opaque_types))
        && shared::is_delegatable_return(&method.return_type);

    let body = if can_delegate {
        let (preamble, call_args) = opaque_method_arguments(method, opaque_types, core_import);
        let refs_preamble = preamble;
        let has_mut_methods = typ
            .methods
            .iter()
            .any(|m| matches!(m.receiver.as_ref(), Some(ReceiverKind::RefMut)));
        // The lock is taken inside the detached closure: waiting for it while holding the GVL
        // stalls every Ruby thread, and deadlocks if the lock holder needs a host callback. ~keep
        let (inner_setup, lock) = if has_mut_methods {
            (
                "let inner = std::sync::Arc::clone(&self.inner);\n        ",
                "#[allow(unused_mut)]\n            let mut inner = alef_magnus_lock(&inner)?;\n            ",
            )
        } else {
            ("let inner = self.inner.clone();\n        ", "")
        };
        let core_call = format!("inner.{}({})", method.name, call_args);
        let result_wrap =
            super::super::method_result_wrap::method_bytes_result(method, "result").unwrap_or_else(|| {
                generators::wrap_return_with_mutex_mapped(
                    &crate::codegen::generators::binding_helpers::apply_return_newtype_unwrap(
                        "result",
                        &method.return_newtype_wrapper,
                    ),
                    &method.return_type,
                    type_name,
                    opaque_types,
                    mutex_types,
                    true,
                    method.returns_ref,
                    method.returns_cow,
                    mapper,
                )
            });
        let locked_receiver = format!(
            "inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).{}({})",
            method.name, call_args
        );
        let locked = crate::codegen::handle_locks::held_await(
            if needs_mutex { &locked_receiver } else { &core_call },
            &method.params,
            mutex_types,
            needs_mutex.then_some((type_name, is_ref_mut_receiver)),
        );
        // The receiver is then locked with the arguments, in the one order both are taken in. ~keep
        let refusable = locked.is_some() || !lock.is_empty();
        let (lock, awaited) = match locked {
            Some(locked) => ("", locked),
            None => (lock, format!("{core_call}.await")),
        };
        let same_object = if is_ref_mut_receiver {
            crate::codegen::handle_locks::same_object_checks(
                &method.params,
                mutex_types,
                type_name,
                "&self.inner",
                |message| {
                    format!(
                        "magnus::Error::new(magnus::Ruby::get().expect(\"a Ruby thread\").exception_runtime_error(), \
                         \"{message}\")"
                    )
                },
            )
        } else {
            String::new()
        };
        let drive = format!("alef_runtime.block_on(async {{ {awaited} }})");
        // A refused lock ends the closure with `None`, so it raises with the GVL held again.
        let drive = if lock.is_empty() {
            drive
        } else {
            format!("{lock}Some({drive})")
        };
        let refusal = if refusable {
            ".ok_or_else(alef_magnus_busy)?"
        } else {
            ""
        };
        let result = format!(
            "let alef_runtime = alef_magnus_runtime()?;\n        \
             let result = alef_magnus_block_on(move || {{\n            {drive}\n        }})?{refusal};\n        "
        );
        let unwrap_error = if method.error_type.is_some() {
            "let result = result.map_err(alef_magnus_err)?;\n        "
        } else {
            ""
        };
        let require = require_promoted(&method.params, |_| false);
        format!("{require}{same_object}{bridges}{refs_preamble}{inner_setup}{result}{unwrap_error}Ok({result_wrap})")
    } else {
        gen_magnus_unimplemented_body(
            &method.return_type,
            &format!("{}_async", method.name),
            ASYNC_RETURN_IS_FALLIBLE,
        )
    };
    // See `gen_opaque_instance_method`. The registration side names `{method}_async`, and
    // `module_init` gates that statement on this same `method.cfg`. ~keep
    let method_cfg = method.rust_cfg_attribute();
    format!(
        "{method_cfg}fn {}_async(&self, {params}) -> {return_annotation} {{\n        \
         {body}\n    \
         }}",
        method.name
    )
}
