//! Additive `*Async` entry points for sync core work.
//!
//! NAPI executes a sync `#[napi] fn` on the JS thread, so a blocking core call stalls the event
//! loop for its whole duration. A sync function cannot yield, and changing its signature would be
//! a breaking change for existing callers. These helpers instead emit a second entry point that
//! hands the same work to NAPI's libuv thread pool through `AsyncTask` and resolves a Promise on
//! the JS thread. The binding value never crosses the boundary; only owned Rust data does.

use crate::core::ir::{ParamDef, TypeRef};
use ahash::AHashSet;

/// True when the value can cross into a `Task` and back: owned Rust data, no opaque handle and no
/// borrow of the receiver. Opaque values are JS objects tied to an `Env`, and a capsule holds a
/// native pointer that only the creating thread may use.
pub(super) fn value_is_task_safe(
    ty: &TypeRef,
    opaque_types: &AHashSet<String>,
    capsule_types: &AHashSet<String>,
    env_bound_types: &AHashSet<String>,
) -> bool {
    match ty {
        TypeRef::Primitive(_)
        | TypeRef::String
        | TypeRef::Char
        | TypeRef::Bytes
        | TypeRef::Path
        | TypeRef::Json
        | TypeRef::Duration
        | TypeRef::Unit => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            value_is_task_safe(inner, opaque_types, capsule_types, env_bound_types)
        }
        TypeRef::Map(key, value) => {
            value_is_task_safe(key, opaque_types, capsule_types, env_bound_types)
                && value_is_task_safe(value, opaque_types, capsule_types, env_bound_types)
        }
        TypeRef::Named(name) => {
            !opaque_types.contains(name.as_str())
                && !capsule_types.contains(name.as_str())
                && !env_bound_types.contains(name.as_str())
        }
    }
}

/// True when a sync call can be re-exposed as an `AsyncTask`: every parameter and the return are
/// owned data, and the call does not return a borrow of its receiver.
pub(super) fn call_supports_async_variant(
    params: &[ParamDef],
    return_type: &TypeRef,
    returns_ref: bool,
    returns_cow: bool,
    opaque_types: &AHashSet<String>,
    capsule_types: &AHashSet<String>,
    env_bound_types: &AHashSet<String>,
) -> bool {
    !returns_ref
        && !returns_cow
        && value_is_task_safe(return_type, opaque_types, capsule_types, env_bound_types)
        && params
            .iter()
            .all(|param| value_is_task_safe(&param.ty, opaque_types, capsule_types, env_bound_types))
}

/// The shared task wrapper. One concrete type lets every generated entry point name it in a
/// return type (`AsyncTask<AlefAsyncTask<T>>`) without minting a struct per function.
pub(super) fn gen_task_runtime() -> String {
    r#"/// Runs a blocking core call on NAPI's libuv thread pool so the JS event loop stays free.
///
/// Generated `*Async` entry points box the owned work here. A panic is caught and turned into a
/// rejected Promise: unwinding across the NAPI boundary would abort the process. It lives in a
/// module so a probe that compiles only the emitted data conversions ignores it.
pub mod alef_async_task {
    pub struct AlefAsyncTask<T> {
        work: Option<Box<dyn FnOnce() -> napi::Result<T> + Send>>,
    }

    impl<T> AlefAsyncTask<T> {
        pub fn new(work: Box<dyn FnOnce() -> napi::Result<T> + Send>) -> Self {
            Self { work: Some(work) }
        }
    }

    impl<T> napi::Task for AlefAsyncTask<T>
    where
        T: Send + 'static + napi::bindgen_prelude::ToNapiValue + napi::bindgen_prelude::TypeName,
    {
        type Output = T;
        type JsValue = T;

        fn compute(&mut self) -> napi::Result<Self::Output> {
            let work = self
                .work
                .take()
                .ok_or_else(|| napi::Error::from_reason("alef async task ran twice"))?;
            match std::panic::catch_unwind(std::panic::AssertUnwindSafe(work)) {
                Ok(result) => result,
                Err(_) => Err(napi::Error::from_reason("core call panicked")),
            }
        }

        fn resolve(&mut self, _env: napi::Env, output: Self::Output) -> napi::Result<Self::JsValue> {
            Ok(output)
        }
    }
}
"#
    .to_string()
}

/// Close an infallible body into the `napi::Result` the task returns, without assuming the body
/// is a single expression: a unit call can be a statement, and a promoted/coerced body can hold
/// several `let` bindings.
fn task_body(body: &str, return_type: &str, fallible: bool) -> String {
    if fallible {
        body.to_string()
    } else if body.trim_end().ends_with(';') {
        format!("{body}\n        Ok(())")
    } else if return_type == "()" {
        format!("{body};\n        Ok(())")
    } else {
        format!("Ok({{ {body} }})")
    }
}

/// Render the async variant of a sync free function from its already-prepared body.
pub(super) fn gen_function_variant(
    rust_name: &str,
    js_name: &str,
    params: &str,
    return_type: &str,
    body: &str,
    fallible: bool,
    cfg_attr: &str,
) -> String {
    let body = task_body(body, return_type, fallible);
    format!(
        "{cfg_attr}#[napi(js_name = \"{js_name}\")]\npub fn {rust_name}({params}) -> \
         napi::bindgen_prelude::AsyncTask<alef_async_task::AlefAsyncTask<{return_type}>> {{\n    \
         napi::bindgen_prelude::AsyncTask::new(alef_async_task::AlefAsyncTask::new(Box::new(move || {{ {body} }})))\n}}"
    )
}

/// Render the async variant of a sync opaque instance method. The sync body reaches the receiver
/// as `self.inner`; the task owns a clone, so rewrite it to `inner` before boxing the work.
pub(super) fn gen_method_variant(
    rust_name: &str,
    js_name: &str,
    params: &str,
    return_type: &str,
    body: &str,
    fallible: bool,
    cfg_attr: &str,
) -> String {
    // Some prepared bodies are formatted from a token stream (`self . inner`), others are written
    // by hand (`self.inner`); both reach the same field and must move onto the owned clone.
    let body = body.replace("self.inner", "inner").replace("self . inner", "inner");
    let body = task_body(&body, return_type, fallible);
    let params = if params.is_empty() {
        "&self".to_string()
    } else {
        format!("&self, {params}")
    };
    format!(
        "{cfg_attr}#[napi(js_name = \"{js_name}\")]\npub fn {rust_name}({params}) -> \
         napi::bindgen_prelude::AsyncTask<alef_async_task::AlefAsyncTask<{return_type}>> {{\n    \
         let inner = self.inner.clone();\n    \
         napi::bindgen_prelude::AsyncTask::new(alef_async_task::AlefAsyncTask::new(Box::new(move || {{ {body} }})))\n}}"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn method_variant_rewrites_the_receiver_to_the_owned_clone() {
        let output = gen_method_variant(
            "set_parse_timeout_ms_async",
            "setParseTimeoutMsAsync",
            "timeout_ms: Option<u64>",
            "()",
            "self.inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner).set_parse_timeout_ms(timeout_ms);",
            false,
            "",
        );
        assert!(
            output.matches("self.inner").count() == 1,
            "only the receiver clone may name `self`:\n{output}"
        );
        assert!(output.contains("let inner = self.inner.clone();"), "{output}");
        assert!(
            output.contains("inner.lock().unwrap_or_else(std::sync::PoisonError::into_inner)"),
            "{output}"
        );

        let tokenized = gen_method_variant(
            "set_parse_timeout_ms_async",
            "setParseTimeoutMsAsync",
            "timeout_ms: Option<u64>",
            "()",
            "let timeout_ms_core = (timeout_ms) . map (| value | (value) . 0) ;\nself . inner . lock () . unwrap () . set_parse_timeout_ms (timeout_ms_core)",
            false,
            "",
        );
        assert!(
            !tokenized.contains("self . inner"),
            "a token-stream body must also move onto the clone:\n{tokenized}"
        );
    }
}
