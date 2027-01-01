//! Where the PHP binding meets the callback runtime of `php_callbacks.rs.jinja`: which builds get
//! it, and how generated calls into the core are routed through it.

use crate::core::backend::GeneratedFile;
use crate::core::config::{BridgeBinding, ResolvedCrateConfig};
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, TypeRef};
use ahash::AHashSet;
use std::cell::RefCell;

/// The `options_type` and field of each bridge a call passes in an options struct.
type OptionsFields = Vec<(String, String)>;

thread_local! {
    /// `Some` while a binding that runs PHP callbacks is being rendered.
    static ROUTING: RefCell<Option<OptionsFields>> = const { RefCell::new(None) };
}

/// Whether the binding runs PHP callbacks: some bridge PHP emits takes host objects.
pub(crate) fn enabled(api: &ApiSurface, config: &ResolvedCrateConfig) -> bool {
    crate::backends::php::trait_bridge::active_bridges(config).any(|bridge| {
        !bridge.php_callbacks_unsupported()
            && crate::backends::php::trait_bridge::active_bridge_trait(bridge, api).is_some()
    })
}

/// Routes the calls rendered while it lives through the callback runtime.
pub(crate) struct Routing(Option<OptionsFields>);

impl Routing {
    pub(crate) fn of(api: &ApiSurface, config: &ResolvedCrateConfig) -> Self {
        let fields = enabled(api, config).then(|| options_fields(config));
        Self(ROUTING.replace(fields))
    }
}

fn options_fields(config: &ResolvedCrateConfig) -> OptionsFields {
    crate::backends::php::trait_bridge::active_bridges(config)
        .filter(|bridge| bridge.bind_via == BridgeBinding::OptionsField && !bridge.php_callbacks_unsupported())
        .filter_map(|bridge| {
            Some((
                bridge.options_type.clone()?,
                bridge.resolved_options_field()?.to_owned(),
            ))
        })
        .collect()
}

impl Drop for Routing {
    fn drop(&mut self) {
        ROUTING.set(self.0.take());
    }
}

pub(crate) fn routed() -> bool {
    ROUTING.with_borrow(Option::is_some)
}

/// The `ModuleBuilder` call that releases a request's PHP objects when the request ends.
pub(crate) fn shutdown_hook() -> &'static str {
    if routed() {
        "\n            .request_shutdown_function(callbacks::request_shutdown)"
    } else {
        ""
    }
}

/// `callbacks.rs`, beside `lib.rs`.
pub(crate) fn runtime_file(api: &ApiSurface, output_dir: &str) -> GeneratedFile {
    let has_tokio = api.functions.iter().any(|function| function.is_async)
        || api
            .types
            .iter()
            .any(|ty| ty.methods.iter().any(|method| method.is_async));
    let runtime =
        crate::backends::php::template_env::render("php_callbacks.rs.jinja", crate::alef_context! { has_tokio });
    let header = crate::core::hash::header(crate::core::hash::CommentStyle::DoubleSlash);
    GeneratedFile {
        path: std::path::PathBuf::from(output_dir).join("callbacks.rs"),
        content: format!("{header}{runtime}"),
        generated_header: false,
    }
}

/// What a call borrows that may be unable to leave the request thread: the receiver and the
/// opaque handles among `params`.
pub(crate) fn borrowed<'a>(receiver: bool, params: &'a [ParamDef], opaque_types: &AHashSet<String>) -> Vec<&'a str> {
    fn names_opaque(ty: &TypeRef, opaque_types: &AHashSet<String>) -> bool {
        match ty {
            TypeRef::Named(name) => opaque_types.contains(name),
            TypeRef::Optional(inner) | TypeRef::Vec(inner) => names_opaque(inner, opaque_types),
            _ => false,
        }
    }
    let handles = params
        .iter()
        .filter(|param| names_opaque(&param.ty, opaque_types))
        .map(|param| param.name.as_str());
    receiver.then_some("self").into_iter().chain(handles).collect()
}

/// `body`, a whole method body, run through `callbacks::pinned`: for one whose call is not routed.
/// Each error it converts is noted first, so that the exception a callback threw is rethrown.
pub(crate) fn pin(body: String, return_annotation: &str) -> String {
    if routed() {
        let body = body.replace(
            ".map_err(",
            ".inspect_err(|error| crate::callbacks::alef_note!(error)).map_err(",
        );
        format!("crate::callbacks::pinned(|| -> {return_annotation} {{\n        {body}\n    }})")
    } else {
        body
    }
}

/// The arguments of `alef_call!`.
fn call_arguments(call: &str, borrowed: &[&str]) -> String {
    std::iter::once(call)
        .chain(borrowed.iter().copied())
        .collect::<Vec<_>>()
        .join(", ")
}

/// `call`, an expression calling into the core crate, run through the callback runtime.
pub(crate) fn route(call: String, borrowed: &[&str]) -> String {
    if !routed() {
        return call;
    }
    // An argument decoded with `?` leaves the closure the call moves into, so its error has to be
    // one that can cross threads.
    if call.contains(")?") {
        let call = call
            .replace(
                "ext_php_rs::exception::PhpException::from_message(",
                "crate::callbacks::CallError(",
            )
            .replace("PhpException::from_message(", "crate::callbacks::CallError(");
        let call = format!("Ok::<_, crate::callbacks::CallError>({call})");
        format!("crate::callbacks::alef_call!({})?", call_arguments(&call, borrowed))
    } else {
        format!("crate::callbacks::alef_call!({})", call_arguments(&call, borrowed))
    }
}

/// `body` with each `WORKER_RUNTIME.block_on(..)` it contains run through the callback runtime.
pub(crate) fn route_blocking(body: String, borrowed: &[&str]) -> String {
    const BLOCK_ON: &str = "WORKER_RUNTIME.block_on(";
    if !routed() {
        return body;
    }
    let mut routed_body = String::with_capacity(body.len());
    let mut rest = body.as_str();
    while let Some(start) = rest.find(BLOCK_ON) {
        let Some(length) = call_length(&rest[start..], BLOCK_ON.len()) else {
            break;
        };
        let call = &rest[start..start + length];
        routed_body.push_str(&rest[..start]);
        rest = &rest[start + length..];
        let call = if call.contains(")?") {
            call.replace("ext_php_rs::exception::PhpException", "crate::callbacks::CallError")
                .replace("PhpException::from_message(", "crate::callbacks::CallError(")
        } else {
            call.to_owned()
        };
        routed_body.push_str(&format!(
            "crate::callbacks::alef_call!({})",
            call_arguments(&call, borrowed)
        ));
    }
    routed_body.push_str(rest);
    routed_body
}

/// The length of the call at the start of `code` whose opening parenthesis ends at `open`.
fn call_length(code: &str, open: usize) -> Option<usize> {
    let mut depth = 1usize;
    let mut in_string = false;
    let mut escaped = false;
    for (index, byte) in code.bytes().enumerate().skip(open) {
        match byte {
            _ if escaped => escaped = false,
            b'\\' if in_string => escaped = true,
            b'"' => in_string = !in_string,
            b'(' if !in_string => depth += 1,
            b')' if !in_string => {
                depth -= 1;
                if depth == 0 {
                    return Some(index + 1);
                }
            }
            _ => {}
        }
    }
    None
}

/// Statements refusing a call that would wait for a lock held by the call running the current
/// callback: a mutex-held receiver or handle, or a visitor passed in an options struct.
///
/// `receiver` is the type of `self`, and `params` those of the wrapper.
pub(crate) fn busy_checks(receiver: Option<&str>, params: &[ParamDef], mutex_types: &AHashSet<String>) -> String {
    ROUTING.with_borrow(|routing| {
        let Some(fields) = routing else {
            return String::new();
        };
        let mut checks = String::new();
        let mut refuse = |each: Option<String>, handle: String| {
            checks.push_str(&crate::backends::php::template_env::render(
                "php_busy_handle_check.jinja",
                crate::alef_context! { each => each, handle => handle },
            ));
            checks.push_str("\n    ");
        };
        if let Some(receiver) = receiver {
            if mutex_types.contains(receiver) {
                refuse(None, "Some(&*self.inner)".to_owned());
            }
            for (_, field) in fields.iter().filter(|(options, _)| options == receiver) {
                refuse(None, format!("self.{field}.as_ref().map(|handle| &**handle.inner)"));
            }
        }
        for param in params {
            let name = &param.name;
            let (ty, optional) = match &param.ty {
                TypeRef::Optional(inner) => (inner.as_ref(), true),
                ty => (ty, param.optional),
            };
            match ty {
                TypeRef::Named(type_name) => {
                    if mutex_types.contains(type_name) {
                        let handle = if optional {
                            format!("{name}.as_ref().map(|value| &*value.inner)")
                        } else {
                            format!("Some(&*{name}.inner)")
                        };
                        refuse(None, handle);
                    }
                    for (_, field) in fields.iter().filter(|(options, _)| options == type_name) {
                        let handle = if optional {
                            format!("{name}.as_ref().and_then(|value| value.{field}.as_ref())")
                        } else {
                            format!("{name}.{field}.as_ref()")
                        };
                        refuse(None, format!("{handle}.map(|handle| &**handle.inner)"));
                    }
                }
                TypeRef::Vec(inner) => {
                    if matches!(inner.as_ref(), TypeRef::Named(type_name) if mutex_types.contains(type_name)) {
                        let values = if optional {
                            format!("{name}.iter().flatten()")
                        } else {
                            format!("{name}.iter()")
                        };
                        refuse(Some(values), "Some(&*value.inner)".to_owned());
                    }
                }
                _ => {}
            }
        }
        checks
    })
}

/// The body of a method that opens a stream: it locks its receiver and runs on the request thread.
pub(crate) fn open_stream(
    body: &str,
    receiver: &str,
    method: Option<&MethodDef>,
    mutex_types: &AHashSet<String>,
) -> String {
    let params = method.map_or(&[][..], |method| method.params.as_slice());
    let checks = busy_checks(Some(receiver), params, mutex_types);
    let body = pin(body.to_owned(), crate::backends::php::STREAM_RESULT_TYPE);
    format!("{checks}{body}")
}

/// `body` behind `checks`, which can throw: a wrapper that could not becomes one that can.
pub(crate) fn refuse_busy(body: String, return_annotation: String, checks: String) -> (String, String) {
    if checks.is_empty() {
        (body, return_annotation)
    } else if return_annotation.starts_with("PhpResult<") {
        (format!("{checks}{body}"), return_annotation)
    } else {
        (
            format!("{checks}Ok({{\n        {body}\n    }})"),
            format!("PhpResult<{return_annotation}>"),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_routing<R>(run: impl FnOnce() -> R) -> R {
        let previous = ROUTING.replace(Some(vec![("Options".to_owned(), "visitor".to_owned())]));
        let result = run();
        ROUTING.set(previous);
        result
    }

    #[test]
    fn calls_are_untouched_without_callback_bridges() {
        assert_eq!(route("core::run()".into(), &["self"]), "core::run()");
        assert_eq!(
            route_blocking("WORKER_RUNTIME.block_on(async { f().await })".into(), &[]),
            "WORKER_RUNTIME.block_on(async { f().await })"
        );
    }

    #[test]
    fn a_blocking_call_is_wrapped_whole_past_parentheses_in_strings() {
        let body = r#"let r = WORKER_RUNTIME.block_on(async { f(")").await }).map_err(e)?;"#;
        assert_eq!(
            with_routing(|| route_blocking(body.into(), &["self"])),
            r#"let r = crate::callbacks::alef_call!(WORKER_RUNTIME.block_on(async { f(")").await }), self).map_err(e)?;"#
        );
    }

    #[test]
    fn a_fallible_argument_leaves_the_closure_as_a_sendable_error() {
        let call = "f(serde_json::from_str(&x).map_err(|e| PhpException::from_message(e.to_string()))?)";
        let routed = with_routing(|| route(call.into(), &[]));
        assert!(routed.starts_with("crate::callbacks::alef_call!(Ok::<_, crate::callbacks::CallError>(f("));
        assert!(
            routed.contains("crate::callbacks::CallError(e.to_string())"),
            "{routed}"
        );
        assert!(routed.ends_with("))?"), "{routed}");
    }

    #[test]
    fn a_method_taking_a_held_handle_or_visitor_options_is_refused_and_can_throw() {
        let param = |name: &str, ty: &str, optional: bool| ParamDef {
            name: name.into(),
            ty: TypeRef::Named(ty.into()),
            optional,
            ..ParamDef::default()
        };
        let mutex_types: AHashSet<String> = ["Counter".to_owned()].into_iter().collect();
        let params = [param("other", "Counter", false), param("options", "Options", true)];

        let checks = with_routing(|| busy_checks(Some("Counter"), &params, &mutex_types));
        let (body, annotation) = refuse_busy("value".into(), "i64".into(), checks.clone());

        assert_eq!(checks.matches("reject_busy").count(), 3, "{checks}");
        assert!(body.starts_with(&checks) && body.contains("Ok({"), "{body}");
        assert_eq!(annotation, "PhpResult<i64>");
        assert!(busy_checks(Some("Counter"), &params, &mutex_types).is_empty());
    }
}
