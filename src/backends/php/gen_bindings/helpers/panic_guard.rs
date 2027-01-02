//! Turning a panic inside a binding method into a PHP exception.
//!
//! ext-php-rs catches a panic in a generated method and throws it as a PHP `Error`, which
//! `catch (Exception)` does not catch. The range checks on integer conversions panic (see
//! `codegen::checked_int`), and so can the wrapped library; the guard throws both as an `Exception`.

use crate::core::ir::{ParamDef, TypeRef};
use ahash::AHashSet;

/// The function every guarded method body runs in. It is part of each generated PHP crate.
pub(crate) const PANIC_GUARD_DEFINITION: &str = r#"/// Run a binding method body, turning a panic into a PHP `Exception`.
#[allow(dead_code)]
fn __alef_catch_panic<T>(body: impl FnOnce() -> PhpResult<T>) -> PhpResult<T> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(body)).unwrap_or_else(|payload| {
        let message = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("Rust panic");
        Err(ext_php_rs::exception::PhpException::from_message(message.to_string()))
    })
}"#;

/// Run a body that already evaluates to a `Result` with a `PhpException` under the guard.
pub(crate) fn catch_panics(body: &str) -> String {
    format!("__alef_catch_panic(|| {{\n        {body}\n    }})")
}

/// Guard a method body that can fail or that converts a value the caller supplied, either a
/// parameter or (`converts_receiver`) the fields of the object the method is called on.
///
/// Returns the body and the return type the method must declare: an infallible method that converts
/// gains a `PhpResult`, which PHP does not see.
pub(crate) fn guard_panics(
    body: String,
    return_annotation: String,
    params: &[ParamDef],
    opaque_types: &AHashSet<String>,
    enum_names: &AHashSet<String>,
    converts_receiver: bool,
) -> (String, String) {
    if return_annotation.starts_with("PhpResult<") {
        return (catch_panics(&body), return_annotation);
    }
    let converts = converts_receiver
        || body.contains("::try_from(")
        || params.iter().any(|param| {
            // An enum argument is decoded, and throws when it is not one.
            let decodes_enum = matches!(&param.ty, TypeRef::Named(name) if enum_names.contains(name));
            decodes_enum || converts_binding_value(&param.ty, opaque_types, enum_names)
        });
    if !converts {
        return (body, return_annotation);
    }
    let body = format!("__alef_catch_panic(|| Ok({{\n        {body}\n    }}))");
    (body, format!("PhpResult<{return_annotation}>"))
}

/// Whether a parameter of this type goes through a binding-to-core `From` impl.
fn converts_binding_value(ty: &TypeRef, opaque_types: &AHashSet<String>, enum_names: &AHashSet<String>) -> bool {
    match ty {
        TypeRef::Named(name) => !opaque_types.contains(name),
        TypeRef::Char => true,
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Json | TypeRef::Path) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => converts_binding_value(inner, opaque_types, enum_names),
        TypeRef::Map(key, value) => [key, value]
            .into_iter()
            .any(|side| converts_binding_value(side, opaque_types, enum_names)),
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn named_param() -> ParamDef {
        ParamDef {
            name: "record".to_string(),
            ty: TypeRef::Named("Record".to_string()),
            ..ParamDef::default()
        }
    }

    #[test]
    fn a_fallible_method_runs_its_body_under_the_guard() {
        let empty = AHashSet::new();
        let (body, annotation) = guard_panics("run()".into(), "PhpResult<()>".into(), &[], &empty, &empty, false);
        assert_eq!(body, "__alef_catch_panic(|| {\n        run()\n    })");
        assert_eq!(annotation, "PhpResult<()>");
    }

    #[test]
    fn an_infallible_method_that_converts_becomes_fallible() {
        let empty = AHashSet::new();
        let (body, annotation) = guard_panics("run()".into(), "i64".into(), &[named_param()], &empty, &empty, false);
        assert_eq!(body, "__alef_catch_panic(|| Ok({\n        run()\n    }))");
        assert_eq!(annotation, "PhpResult<i64>");
    }

    #[test]
    fn an_infallible_method_without_a_conversion_is_unchanged() {
        let empty = AHashSet::new();
        let opaque = AHashSet::from_iter(["Record".to_string()]);
        let (body, annotation) = guard_panics("run()".into(), "i64".into(), &[named_param()], &opaque, &empty, false);
        assert_eq!((body.as_str(), annotation.as_str()), ("run()", "i64"));
    }
}
