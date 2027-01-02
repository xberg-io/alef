use crate::codegen::generators::map_return;
use crate::core::ir::{FunctionDef, MethodDef, TypeRef};

/// A byte return crosses as a Ruby `String`, not a `Vec<u8>` (`Array` of integers). Returns the
/// complete conversion expression when `method` is a byte-shaped return, so callers skip the
/// generic wrap rather than appending to an expression that already changed type.
pub(super) fn method_bytes_result(method: &MethodDef, expr: &str) -> Option<String> {
    crate::backends::magnus::type_map::bytes_to_ruby(expr, &method.return_type, false, method.returns_ref)
}

/// Same as [`method_bytes_result`] for a free function.
pub(super) fn function_bytes_result(func: &FunctionDef, expr: &str) -> Option<String> {
    crate::backends::magnus::type_map::bytes_to_ruby(expr, &func.return_type, false, func.returns_ref)
}

pub(super) fn non_opaque_method_result_wrap(method: &MethodDef) -> String {
    if method.returns_ref
        && let Some(copy) = crate::codegen::generators::binding_helpers::owned_number_slice("", &method.return_type)
    {
        return copy;
    }
    match &method.return_type {
        TypeRef::Named(_) if method.returns_cow => ".into_owned().into()".to_string(),
        TypeRef::Named(_) | TypeRef::String | TypeRef::Char | TypeRef::Path => ".into()".to_string(),
        TypeRef::Bytes => wrap_bytes(method),
        TypeRef::Duration => ".as_millis() as u64".to_string(),
        TypeRef::Optional(inner) => wrap_optional_method_result(method, inner),
        TypeRef::Map(_, _) => wrap_map(method),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Named(_)) => wrap_vec_named(method),
        _ => String::new(),
    }
}

fn wrap_bytes(method: &MethodDef) -> String {
    if method.returns_cow {
        ".into_owned().into()".to_string()
    } else if method.returns_ref {
        ".to_vec()".to_string()
    } else {
        ".into()".to_string()
    }
}

fn wrap_optional_method_result(method: &MethodDef, inner: &TypeRef) -> String {
    match inner {
        TypeRef::String | TypeRef::Char if method.returns_cow => ".map(|v| v.into_owned())".to_string(),
        TypeRef::String | TypeRef::Char if method.returns_ref => ".map(|v| v.to_owned())".to_string(),
        TypeRef::Path => ".map(|v| v.to_string_lossy().to_string())".to_string(),
        TypeRef::Duration => ".map(|v| v.as_millis() as u64)".to_string(),
        TypeRef::Bytes if method.returns_cow => ".map(|v| v.into_owned().into())".to_string(),
        TypeRef::Bytes if method.returns_ref => ".map(|v| v.to_vec())".to_string(),
        TypeRef::Named(_) => wrap_optional_named(method),
        TypeRef::Vec(vec_inner) if matches!(vec_inner.as_ref(), TypeRef::Named(_)) => wrap_optional_vec_named(method),
        _ => String::new(),
    }
}

fn wrap_map(method: &MethodDef) -> String {
    // `map_return` of an empty expression is the suffix that converts the call. ~keep
    map_return(
        "",
        &method.return_type,
        &Default::default(),
        method.returns_ref,
        method.returns_cow,
        true,
    )
    .unwrap_or_default()
}

fn wrap_optional_named(method: &MethodDef) -> String {
    if method.returns_cow {
        ".map(|v| v.into_owned().into())".to_string()
    } else if method.returns_ref {
        ".map(|v| v.clone().into())".to_string()
    } else {
        ".map(Into::into)".to_string()
    }
}

fn wrap_vec_named(method: &MethodDef) -> String {
    if method.returns_ref {
        ".iter().map(|v| v.clone().into()).collect()".to_string()
    } else {
        ".into_iter().map(Into::into).collect()".to_string()
    }
}

fn wrap_optional_vec_named(method: &MethodDef) -> String {
    if method.returns_ref {
        ".as_ref().map(|v| v.iter().map(|x| x.clone().into()).collect())".to_string()
    } else {
        ".map(|v| v.into_iter().map(Into::into).collect())".to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::non_opaque_method_result_wrap;
    use crate::core::ir::{MethodDef, TypeRef};

    fn optional_cow_string_method() -> MethodDef {
        MethodDef {
            name: "text".to_string(),
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
            returns_cow: true,
            ..MethodDef::default()
        }
    }

    #[test]
    fn optional_cow_string_uses_into_owned_not_to_owned() {
        // `Cow::to_owned()` returns another `Cow`, so the old `.map(|v| v.to_owned())` left the
        // Ruby binding with `Option<Cow>` where it declares `Option<String>`.
        assert_eq!(
            non_opaque_method_result_wrap(&optional_cow_string_method()),
            ".map(|v| v.into_owned())"
        );
    }

    #[test]
    fn optional_cow_named_is_owned_before_conversion() {
        let method = MethodDef {
            return_type: TypeRef::Optional(Box::new(TypeRef::Named("Widget".into()))),
            returns_cow: true,
            ..MethodDef::default()
        };
        assert_eq!(
            non_opaque_method_result_wrap(&method),
            ".map(|v| v.into_owned().into())"
        );
    }

    /// Negative control: a borrowed optional string keeps `.to_owned()`, which is correct for
    /// `&str` and must not be rewritten to `into_owned`.
    #[test]
    fn borrowed_optional_string_keeps_to_owned() {
        let method = MethodDef {
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
            returns_ref: true,
            ..MethodDef::default()
        };
        assert_eq!(non_opaque_method_result_wrap(&method), ".map(|v| v.to_owned())");
    }
}
