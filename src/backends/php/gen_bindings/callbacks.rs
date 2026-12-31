//! Where the PHP binding meets the callback runtime of `php_callbacks.rs.jinja`: which builds get
//! it, and how generated calls into the core are routed through it.

use crate::core::backend::GeneratedFile;
use crate::core::config::{BridgeBinding, ResolvedCrateConfig, TraitBridgeConfig};
use crate::core::ir::{ApiSurface, ParamDef, TypeRef};
use ahash::AHashSet;
use std::cell::Cell;

thread_local! {
    static ENABLED: Cell<bool> = const { Cell::new(false) };
}

/// Whether the binding runs PHP callbacks: some bridge PHP emits takes host objects.
pub(crate) fn enabled(api: &ApiSurface, config: &ResolvedCrateConfig) -> bool {
    crate::backends::php::trait_bridge::active_bridges(config).any(|bridge| {
        !bridge.php_callbacks_unsupported()
            && crate::backends::php::trait_bridge::active_bridge_trait(bridge, api).is_some()
    })
}

/// Routes the calls rendered while it lives through the callback runtime.
pub(crate) struct Routing(bool);

impl Routing {
    pub(crate) fn of(api: &ApiSurface, config: &ResolvedCrateConfig) -> Self {
        Self(ENABLED.replace(enabled(api, config)))
    }
}

impl Drop for Routing {
    fn drop(&mut self) {
        ENABLED.set(self.0);
    }
}

pub(crate) fn routed() -> bool {
    ENABLED.get()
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

/// [`route`], unless the call hands back a borrow of a guard it takes, which cannot leave the
/// closure the call would move into.
pub(crate) fn route_unless_borrowing_guard(call: String, borrows_guard: bool, borrowed: &[&str]) -> String {
    if borrows_guard { call } else { route(call, borrowed) }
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

/// Statements refusing a call that reuses a visitor handle from inside one of its own callbacks,
/// which would wait for the lock the outer call holds.
/// `params` are those of the wrapper, and `fallible` says whether it can throw.
pub(crate) fn busy_handle_checks(params: &[ParamDef], fallible: bool, bridges: &[TraitBridgeConfig]) -> String {
    if !routed() || !fallible {
        return String::new();
    }
    let mut checks = String::new();
    for bridge in bridges {
        if bridge.bind_via != BridgeBinding::OptionsField || bridge.php_callbacks_unsupported() {
            continue;
        }
        let (Some(options_type), Some(field)) = (bridge.options_type.as_deref(), bridge.resolved_options_field())
        else {
            continue;
        };
        for param in params {
            let (ty, optional) = match &param.ty {
                TypeRef::Optional(inner) => (inner.as_ref(), true),
                ty => (ty, param.optional),
            };
            if !matches!(ty, TypeRef::Named(name) if name == options_type) {
                continue;
            }
            checks.push_str(&crate::backends::php::template_env::render(
                "php_busy_handle_check.jinja",
                crate::alef_context! { param => &param.name, field => field, optional => optional },
            ));
            checks.push_str("\n    ");
        }
    }
    checks
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with_routing<R>(run: impl FnOnce() -> R) -> R {
        let previous = ENABLED.replace(true);
        let result = run();
        ENABLED.set(previous);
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
}
