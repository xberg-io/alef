use super::super::errors::{emit_return_marshalling_indented, emit_return_statement, emit_return_statement_indented};
use super::super::{
    StreamingMethodMeta, cancellation, emit_named_param_setup, emit_named_param_teardown,
    emit_named_param_teardown_indented, needs_param_teardown, returns_ptr, zero_sentinel,
};
use super::constructors::{gen_opaque_factory_method, gen_opaque_static_constructor, is_static_constructor};
use crate::backends::csharp::template_env::render;
use crate::backends::csharp::type_map::csharp_type;
use crate::codegen::naming::{csharp_type_name, to_csharp_name};
use crate::core::config::workspace::ClientConstructorConfig;
use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
use heck::ToLowerCamelCase;
use std::collections::{HashMap, HashSet};

#[allow(clippy::too_many_arguments)]
pub(in crate::backends::csharp::gen_bindings) fn gen_opaque_handle(
    typ: &TypeDef,
    types: &[TypeDef],
    namespace: &str,
    exception_name: &str,
    enum_names: &HashSet<String>,
    streaming_methods: &HashSet<String>,
    streaming_methods_meta: &HashMap<String, StreamingMethodMeta>,
    all_opaque_type_names: &HashSet<String>,
    client_constructor: Option<&ClientConstructorConfig>,
    enum_data_variant_names: &HashSet<String>,
    native_decode_plan: &super::super::native_decode::Plan,
) -> String {
    let has_streaming = typ
        .methods
        .iter()
        .any(|m| streaming_methods.contains(&m.name) && streaming_methods_meta.contains_key(&m.name));
    let has_methods = has_streaming || typ.methods.iter().any(|m| !streaming_methods.contains(&m.name));
    let uses_list = |tr: &TypeRef| -> bool {
        matches!(tr, TypeRef::Vec(_))
            || matches!(tr, TypeRef::Optional(inner) if matches!(inner.as_ref(), TypeRef::Vec(_)))
    };
    let needs_list = has_streaming
        || (has_methods
            && typ
                .methods
                .iter()
                .any(|m| uses_list(&m.return_type) || m.params.iter().any(|p| uses_list(&p.ty))));
    let needs_async = has_streaming
        || (has_methods
            && typ
                .methods
                .iter()
                .any(|m| m.is_async && !streaming_methods.contains(&m.name)));

    let class_name = csharp_type_name(&typ.name);
    let free_method = format!("{}Free", class_name);

    let doc_lines = super::super::sanitize_doc_lines_for_csharp(&typ.doc);
    let has_doc = !doc_lines.is_empty();

    let mut out = render(
        "opaque_handle_header.jinja",
        crate::template::to_value(serde_json::json!({
            "namespace": namespace,
            "class_name": class_name,
            "free_method": free_method,
            "has_methods": has_methods,
            "needs_list": needs_list,
            "needs_async": needs_async,
            "needs_streaming": has_streaming,
            "doc": has_doc,
            "doc_lines": doc_lines,
        })),
    );
    out.push('\n');

    let true_opaque_types = all_opaque_type_names;
    for method in &typ.methods {
        if streaming_methods.contains(&method.name) {
            if let Some(meta) = streaming_methods_meta.get(&method.name) {
                out.push('\n');
                out.push_str(&gen_opaque_streaming_method(method, &class_name, exception_name, meta));
            }
            continue;
        }
        if method.returns_ref_to_owner(&typ.name) {
            continue;
        }
        if is_static_constructor(method, &typ.name) {
            out.push('\n');
            let constructor = |cancellable| {
                gen_opaque_static_constructor(
                    method,
                    &class_name,
                    exception_name,
                    types,
                    enum_names,
                    true_opaque_types,
                    cancellable,
                )
            };
            out.push_str(&constructor(false));
            if super::super::cancellation::method_is_cancellable(method) {
                out.push('\n');
                out.push_str(&constructor(true));
            }
            continue;
        }
        out.push('\n');
        out.push_str(&gen_opaque_method(
            method,
            types,
            &class_name,
            exception_name,
            enum_names,
            true_opaque_types,
            enum_data_variant_names,
            native_decode_plan,
        ));
        if cancellation::method_is_cancellable(method) {
            out.push('\n');
            out.push_str(&gen_opaque_method_variant(
                method,
                types,
                &class_name,
                exception_name,
                enum_names,
                true_opaque_types,
                enum_data_variant_names,
                native_decode_plan,
                true,
            ));
        }
    }

    if let Some(ctor) = client_constructor {
        out.push('\n');
        out.push_str(&gen_opaque_factory_method(&class_name, exception_name, ctor));
    }

    out.push_str("}\n");

    out
}

/// Map a Rust FFI type string to the C# type used in the public factory method signature.
pub(super) fn gen_opaque_streaming_method(
    method: &MethodDef,
    class_name: &str,
    exception_name: &str,
    meta: &StreamingMethodMeta,
) -> String {
    let cs_method_name = to_csharp_name(&method.name);
    let cs_type_name = class_name.to_string();
    let item_pascal = csharp_type_name(&meta.item_type);

    let req_param = method.params.iter().find(|p| matches!(&p.ty, TypeRef::Named(_)));
    let (req_pascal, req_param_name) = match req_param {
        Some(p) => match &p.ty {
            TypeRef::Named(n) => (csharp_type_name(n), p.name.to_lower_camel_case()),
            _ => (item_pascal.clone(), "req".to_string()),
        },
        None => (item_pascal.clone(), "req".to_string()),
    };
    let req_param_type = req_pascal.clone();

    let start_native = format!("{cs_type_name}{cs_method_name}Start");
    let next_native = format!("{cs_type_name}{cs_method_name}Next");
    let free_native = format!("{cs_type_name}{cs_method_name}Free");
    let req_from_json = format!("{req_pascal}FromJson");
    let req_free = format!("{req_pascal}Free");
    let item_to_json = format!("{item_pascal}ToJson");
    let item_free = format!("{item_pascal}Free");

    let doc_lines = super::super::sanitize_doc_lines_for_csharp(&method.doc);
    let has_doc = !doc_lines.is_empty();
    let public_method_name = if cs_method_name.ends_with("Async") {
        cs_method_name.clone()
    } else {
        format!("{cs_method_name}Async")
    };
    render(
        "opaque_streaming_method.jinja",
        crate::template::to_value(serde_json::json!({
            "has_doc": has_doc,
            "doc_lines": doc_lines,
            "method_name": public_method_name,
            "item_type": item_pascal,
            "request_type": req_param_type,
            "request_param": req_param_name,
            "request_from_json": req_from_json,
            "request_free": req_free,
            "start_native": start_native,
            "next_native": next_native,
            "free_native": free_native,
            "item_to_json": item_to_json,
            "item_free": item_free,
            "exception_name": exception_name,
        })),
    )
}

/// The cast an opaque-class wrapper applies to a `byte[]` parameter's length before passing it.
///
/// `nuint` rather than the free-function wrappers' `(UIntPtr)`: the two families spell the same
/// CLR type differently and always have, and this refactor is not the place to unify them.
const BYTES_LEN_CAST: &str = "(nuint)";

/// Emit one argument per line, comma-separated, in the layout the opaque-class call sites use.
fn emit_call_arguments(out: &mut String, args: &[String], arg_template: &str) {
    for (index, arg) in args.iter().enumerate() {
        if index > 0 {
            out.push_str(",\n");
        }
        out.push_str(render(arg_template, crate::alef_context! { arg }).trim_end_matches('\n'));
    }
}

/// Emit the presence companion's guard, when the FFI crate exports one for this method.
///
/// Placed immediately before the primary call and after the receiver guard: every FFI wrapper
/// clears the crate's last-error slot on entry, so a companion invoked second would erase an
/// error the primary had just recorded. A `consumes_receiver` method cannot reach this — an owned
/// receiver has no companion, because the companion would have to re-invoke a method whose first
/// call already removed the handle from the registry. ~keep
fn emit_presence_gate(
    out: &mut String,
    method: &MethodDef,
    cs_native_name: &str,
    call_args: &[String],
    indent: &str,
    exception_name: &str,
    cancellable: bool,
) {
    let failure_block = if method.error_type.is_some() {
        render(
            "last_error_context_throw.jinja",
            crate::alef_context! {
                indent => format!("{indent}    "),
                operation => cs_native_name,
                exception_name,
            },
        )
    } else {
        String::new()
    };
    if let Some(gate) = super::super::result_presence::presence_gate(
        &method.return_type,
        method.receiver.as_ref(),
        cs_native_name,
        &call_args.join(", "),
        indent,
        &failure_block,
        cancellable,
    ) {
        out.push_str(&gate);
    }
}

/// Close the `try` around a cancellable overload with the parameter handle teardown.
fn emit_teardown_finally(
    out: &mut String,
    visible_params: &[crate::core::ir::ParamDef],
    true_opaque_types: &HashSet<String>,
    enum_names: &HashSet<String>,
) {
    out.push_str("        }\n        finally\n        {\n");
    emit_named_param_teardown_indented(out, visible_params, "            ", true_opaque_types, enum_names);
    out.push_str("        }\n");
}

/// Generate a single public method on an opaque handle class.
///
/// The method delegates to `NativeMethods.{TypeName}{MethodName}(this.Handle, ...)`.
#[allow(clippy::too_many_arguments)]
pub(super) fn gen_opaque_method(
    method: &MethodDef,
    types: &[TypeDef],
    class_name: &str,
    exception_name: &str,
    enum_names: &HashSet<String>,
    true_opaque_types: &HashSet<String>,
    enum_data_variant_names: &HashSet<String>,
    native_decode_plan: &super::super::native_decode::Plan,
) -> String {
    gen_opaque_method_variant(
        method,
        types,
        class_name,
        exception_name,
        enum_names,
        true_opaque_types,
        enum_data_variant_names,
        native_decode_plan,
        false,
    )
}

/// `cancellable` renders the overload taking a `CancellationToken`, which the caller has already
/// established the method is eligible for.
#[allow(clippy::too_many_arguments)]
fn gen_opaque_method_variant(
    method: &MethodDef,
    types: &[TypeDef],
    class_name: &str,
    exception_name: &str,
    enum_names: &HashSet<String>,
    true_opaque_types: &HashSet<String>,
    enum_data_variant_names: &HashSet<String>,
    native_decode_plan: &super::super::native_decode::Plan,
    cancellable: bool,
) -> String {
    let mut out = String::new();

    let visible_params: Vec<crate::core::ir::ParamDef> = method.params.clone();

    let method_doc_lines = super::super::sanitize_doc_lines_for_csharp(&method.doc);
    if !method_doc_lines.is_empty() {
        out.push_str(&render(
            "doc_comment_block.jinja",
            crate::alef_context! {
                has_doc => true,
                indent => "    ",
                doc_lines => method_doc_lines,
            },
        ));
    }

    let return_type_str = if method.is_async {
        if method.return_type == TypeRef::Unit {
            "async Task".to_string()
        } else {
            let return_type = csharp_type(&method.return_type);
            render("async_task_return_type.jinja", crate::alef_context! { return_type })
                .trim_end_matches('\n')
                .to_string()
        }
    } else if method.return_type == TypeRef::Unit {
        "void".to_string()
    } else {
        csharp_type(&method.return_type).to_string()
    };

    let method_cs_name = to_csharp_name(&method.name);
    let public_method_name = if method.is_async && !method_cs_name.ends_with("Async") {
        format!("{method_cs_name}Async")
    } else {
        method_cs_name.clone()
    };
    let is_static = method.is_static || method.receiver.is_none();
    let consumes_receiver = method.receiver == Some(ReceiverKind::Owned);
    let static_kw = if is_static { "static " } else { "" };
    // A raw `Handle` read races `Dispose`/consuming methods on another thread: the value can be
    // read as valid and then freed before the native call runs. `BorrowHandle`/`TakeHandle`
    // pin the handle (ref-count or exclusive take) for the lifetime of the native call instead. ~keep
    let receiver_guard_var = if consumes_receiver {
        "handleTransfer"
    } else {
        "handleLease"
    };
    let receiver_guard_call = if consumes_receiver {
        "TakeHandle()"
    } else {
        "BorrowHandle()"
    };
    let receiver_arg = format!("{receiver_guard_var}.Handle");
    out.push_str(
        render(
            "opaque_method_header.jinja",
            crate::alef_context! { static_kw, return_type_str, method_cs_name => public_method_name },
        )
        .trim_end_matches('\n'),
    );

    for (i, param) in visible_params.iter().enumerate() {
        let param_name = param.name.to_lower_camel_case();
        let param_type = csharp_type(&param.ty);
        if param.optional && !param_type.ends_with('?') {
            out.push_str(
                render(
                    "param_decl_optional.jinja",
                    crate::alef_context! { param_type, param_name },
                )
                .trim_end_matches('\n'),
            );
        } else {
            out.push_str(
                render(
                    "param_decl_required.jinja",
                    crate::alef_context! { param_type, param_name },
                )
                .trim_end_matches('\n'),
            );
        }
        if i < visible_params.len() - 1 {
            out.push_str(", ");
        }
    }
    if cancellable {
        if !visible_params.is_empty() {
            out.push_str(", ");
        }
        out.push_str(cancellation::PARAMETER);
    }
    out.push_str(")\n    {\n");

    emit_named_param_setup(
        &mut out,
        &visible_params,
        "        ",
        true_opaque_types,
        exception_name,
        types,
        enum_names,
    );

    let native_suffix = if cancellable { cancellation::NATIVE_SUFFIX } else { "" };
    let cs_native_name = format!("{class_name}{method_cs_name}{native_suffix}");
    // A cancelled call is an ordinary failure path, so the overload frees its parameter handles in
    // a `finally` instead of after the result checks. ~keep
    let teardown_in_finally = cancellable && needs_param_teardown(&visible_params, true_opaque_types, enum_names);

    // Built once and consumed twice: by the primary call below, and by the presence companion's
    // gate. The companion's C signature *is* the primary export's parameter list. ~keep
    let mut call_args = super::super::native_call_args(
        (!is_static).then_some(receiver_arg.as_str()),
        &visible_params,
        true_opaque_types,
        BYTES_LEN_CAST,
    );
    if cancellable {
        call_args.push(cancellation::TOKEN_ARGUMENT.to_string());
    }
    if teardown_in_finally {
        out.push_str("        try\n        {\n");
    }

    if super::super::pinvoke::is_bytes_result_method(method) {
        let mut args_block = String::new();
        let arg_indent = if method.is_async {
            "                "
        } else {
            "            "
        };
        if !is_static {
            args_block.push_str(&render(
                "native_arg_line.jinja",
                crate::alef_context! { indent => arg_indent, arg => &receiver_arg },
            ));
        }
        for param in visible_params.iter() {
            let param_name = param.name.to_lower_camel_case();
            let arg = super::super::native_call_arg(&param.ty, &param_name, param.optional, true_opaque_types);
            args_block.push_str(&render(
                "native_arg_line.jinja",
                crate::alef_context! { indent => arg_indent, arg },
            ));
            if matches!(param.ty, TypeRef::Bytes) {
                args_block.push_str(&render(
                    "native_bytes_len_arg_line.jinja",
                    crate::alef_context! { indent => arg_indent, param_name, optional => param.optional },
                ));
            }
        }
        let mut receiver_guard = if is_static {
            String::new()
        } else {
            let guard_indent = if method.is_async { "            " } else { "        " };
            format!("{guard_indent}using var {receiver_guard_var} = {receiver_guard_call};\n")
        };
        let (mut cancel_arg, mut cancel_check) = (String::new(), String::new());
        if cancellable {
            receiver_guard.insert_str(0, &cancellation::scope_statement("            "));
            cancel_arg = format!(",\n                {}", cancellation::TOKEN_ARGUMENT);
            cancel_check = format!("\n{}", cancellation::check_statement("            ").trim_end());
        }
        out.push_str(&render(
            "opaque_bytes_result_call.jinja",
            crate::alef_context! {
                is_async => method.is_async,
                native_method_name => &cs_native_name,
                args_block => &args_block,
                exception_name,
                consumes_receiver,
                receiver_guard,
                cancel_arg,
                cancel_check,
            },
        ));
        if teardown_in_finally {
            emit_teardown_finally(&mut out, &visible_params, true_opaque_types, enum_names);
        }
        out.push_str("    }\n\n");
        return out;
    }

    if method.is_async {
        if method.return_type == TypeRef::Unit {
            out.push_str("        await Task.Run(() =>\n        {\n");
        } else {
            out.push_str("        return await Task.Run(() =>\n        {\n");
        }

        if cancellable {
            out.push_str(&cancellation::scope_statement("            "));
        }
        if !is_static {
            out.push_str(&format!(
                "            using var {receiver_guard_var} = {receiver_guard_call};\n"
            ));
        }

        emit_presence_gate(
            &mut out,
            method,
            &cs_native_name,
            &call_args,
            "            ",
            exception_name,
            cancellable,
        );

        if method.return_type != TypeRef::Unit {
            out.push_str("            var nativeResult = ");
        } else {
            out.push_str("            ");
        }

        out.push_str(&render(
            "native_call_start.jinja",
            crate::alef_context! { method_name => &cs_native_name },
        ));
        emit_call_arguments(&mut out, &call_args, "indented_arg_async.jinja");
        out.push_str("\n            );\n");
        if consumes_receiver {
            out.push_str(&render(
                "consumed_handle_invalidate.jinja",
                crate::alef_context! { indent => "            " },
            ));
        }
        if cancellable {
            out.push_str(&cancellation::check_statement("            "));
        }

        if method.return_type != TypeRef::Unit && returns_ptr(&method.return_type) {
            let zero = zero_sentinel(&method.return_type);
            if matches!(method.return_type, TypeRef::Optional(_)) {
                out.push_str(&render(
                    "null_result_return.jinja",
                    crate::alef_context! { indent => "            ", zero },
                ));
            } else {
                out.push_str(&render(
                    "null_result_throw.jinja",
                    crate::alef_context! { indent => "            ", exception_name, cs_native_name, zero },
                ));
            }
        } else if method.error_type.is_some() {
            out.push_str(&render(
                "last_error_context_throw.jinja",
                crate::alef_context! { indent => "            ", operation => &cs_native_name, exception_name },
            ));
        }

        emit_return_marshalling_indented(
            &mut out,
            &method.return_type,
            "            ",
            enum_names,
            true_opaque_types,
            &HashSet::new(),
            enum_data_variant_names,
            native_decode_plan,
        );
        if !teardown_in_finally {
            emit_named_param_teardown_indented(
                &mut out,
                &visible_params,
                "            ",
                true_opaque_types,
                enum_names,
            );
        }
        emit_return_statement_indented(&mut out, &method.return_type, "            ");
        out.push_str("        });\n");
        if teardown_in_finally {
            emit_teardown_finally(&mut out, &visible_params, true_opaque_types, enum_names);
        }
    } else {
        if !is_static {
            out.push_str(&format!(
                "        using var {receiver_guard_var} = {receiver_guard_call};\n"
            ));
        }

        emit_presence_gate(
            &mut out,
            method,
            &cs_native_name,
            &call_args,
            "        ",
            exception_name,
            false,
        );

        if method.return_type != TypeRef::Unit {
            out.push_str("        var nativeResult = ");
        } else {
            out.push_str("        ");
        }

        out.push_str(&render(
            "native_call_start.jinja",
            crate::alef_context! { method_name => &cs_native_name },
        ));
        emit_call_arguments(&mut out, &call_args, "indented_arg_sync.jinja");
        out.push_str("\n        );\n");
        if consumes_receiver {
            out.push_str(&render(
                "consumed_handle_invalidate.jinja",
                crate::alef_context! { indent => "        " },
            ));
        }

        if method.return_type != TypeRef::Unit && returns_ptr(&method.return_type) {
            let zero = zero_sentinel(&method.return_type);
            if matches!(method.return_type, TypeRef::Optional(_)) {
                out.push_str(&render(
                    "null_result_return.jinja",
                    crate::alef_context! { indent => "        ", zero },
                ));
            } else {
                out.push_str(&render(
                    "null_result_throw.jinja",
                    crate::alef_context! { indent => "        ", exception_name, cs_native_name, zero },
                ));
            }
        } else if method.error_type.is_some() {
            out.push_str(&render(
                "last_error_context_throw.jinja",
                crate::alef_context! { indent => "        ", operation => &cs_native_name, exception_name },
            ));
        }

        emit_return_marshalling_indented(
            &mut out,
            &method.return_type,
            "        ",
            enum_names,
            true_opaque_types,
            &HashSet::new(),
            enum_data_variant_names,
            native_decode_plan,
        );
        emit_named_param_teardown(&mut out, &visible_params, true_opaque_types, enum_names);
        emit_return_statement(&mut out, &method.return_type);
    }

    out.push_str("    }\n");
    out
}

#[cfg(test)]
mod stream_open_error_regressions {
    use super::*;
    use crate::core::ir::ParamDef;

    fn generated() -> String {
        let method = MethodDef {
            name: "chat_stream".to_string(),
            params: vec![ParamDef {
                name: "req".to_string(),
                ty: TypeRef::Named("ChatRequest".to_string()),
                ..ParamDef::default()
            }],
            receiver: Some(ReceiverKind::Ref),
            ..MethodDef::default()
        };
        let meta = StreamingMethodMeta {
            owner_type: "DefaultClient".to_string(),
            item_type: "ChatChunk".to_string(),
        };
        gen_opaque_streaming_method(&method, "DefaultClient", "SampleException", &meta)
    }

    /// Freeing the request handle clears the native last-error state, so the exception for a
    /// rejected stream start must be built before the free. After the free the state is empty and
    /// the exception reads "Unknown error" with no kind, status or retry delay.
    #[test]
    fn a_rejected_stream_start_builds_its_exception_before_freeing_the_request() {
        let generated = generated();
        let start = generated.find("if (streamHandle == 0)").expect("stream start check");
        let after_check = &generated[start..];
        let build = after_check
            .find("SampleException.FromLastError(")
            .expect("exception built from the native error");
        let free = after_check
            .find("NativeMethods.ChatRequestFree(")
            .expect("request handle freed");
        assert!(
            build < free,
            "the request free clears the native last-error state before it is read:\n{generated}"
        );
        assert!(
            after_check[free..].contains("throw startError;"),
            "the exception built before the free must be the one thrown:\n{generated}"
        );
    }

    #[test]
    fn a_mid_stream_error_is_built_from_the_native_error_without_another_native_call() {
        let generated = generated();
        let check = generated
            .find("if (NativeMethods.LastErrorCode() != 0)")
            .expect("mid-stream error check");
        let after_check = &generated[check..];
        let body = after_check.find('{').expect("error branch body");
        let build = after_check.find("FromLastError(").expect("exception built");
        assert!(
            !after_check[body..build].contains("NativeMethods."),
            "a native call between the failed read and the error read clears the state:\n{generated}"
        );
    }
}
