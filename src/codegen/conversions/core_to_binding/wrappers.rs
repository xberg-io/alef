use crate::core::ir::{CoreWrapper, TypeRef};

/// Apply CoreWrapper transformations for core→binding direction.
/// Unwraps Arc, converts Cow→String, Bytes→Vec<u8>.
pub(super) fn apply_core_wrapper_from_core(
    conversion: &str,
    name: &str,
    ty: &TypeRef,
    core_wrapper: &CoreWrapper,
    vec_inner_core_wrapper: &CoreWrapper,
    optional: bool,
) -> String {
    if *vec_inner_core_wrapper == CoreWrapper::Arc {
        return conversion
            .replace(".map(Into::into).collect()", ".map(|v| (*v).clone().into()).collect()")
            .replace(
                "map(|v| v.into_iter().map(Into::into)",
                "map(|v| v.into_iter().map(|v| (*v).clone().into())",
            )
            .replace(".into_iter().collect()", ".into_iter().map(|v| (*v).clone()).collect()");
    }

    match core_wrapper {
        CoreWrapper::None | CoreWrapper::StaticStr => conversion.to_string(),
        CoreWrapper::Cow | CoreWrapper::Box => cow_or_box_from_core(conversion, name, optional),
        CoreWrapper::Arc => arc_from_core(conversion, name, ty, optional),
        CoreWrapper::Bytes => bytes_from_core(conversion, name, optional),
        CoreWrapper::ArcMutex => arc_mutex_from_core(conversion, name, optional),
    }
}

fn cow_or_box_from_core(conversion: &str, name: &str, optional: bool) -> String {
    let prefix = format!("{name}: ");
    let already_some_wrapped = conversion
        .strip_prefix(&prefix)
        .is_some_and(|expr| expr.starts_with("Some("));
    if optional {
        format!("{name}: val.{name}.as_ref().map(|v| v.to_string())")
    } else if already_some_wrapped {
        format!("{name}: Some(val.{name}.to_string())")
    } else {
        format!("{name}: val.{name}.to_string()")
    }
}

fn arc_from_core(conversion: &str, name: &str, ty: &TypeRef, optional: bool) -> String {
    if conversion.contains("{ inner: Arc::new(") {
        return conversion.replace("{ inner: Arc::new(v) }", "{ inner: v }").replace(
            &format!("{{ inner: Arc::new(val.{name}) }}"),
            &format!("{{ inner: val.{name} }}"),
        );
    }
    let Some(expr) = conversion.strip_prefix(&format!("{name}: ")) else {
        return conversion.to_string();
    };
    if optional {
        return format!("{name}: {}", clone_out_of_optional_arc(expr, name, ty));
    }
    let string_passthrough = format!("val.{name}.to_string()");
    let unwrapped = if expr == string_passthrough {
        if matches!(ty, TypeRef::Json) {
            format!("(*val.{name}).clone().to_string()")
        } else {
            expr.to_string()
        }
    } else {
        expr.replace(&format!("val.{name}"), &format!("(*val.{name}).clone()"))
    };
    format!("{name}: {unwrapped}")
}

fn bytes_from_core(conversion: &str, name: &str, optional: bool) -> String {
    let Some(expr) = conversion.strip_prefix(&format!("{name}: ")) else {
        return conversion.to_string();
    };
    let already_converted_non_opt = expr == format!("val.{name}.to_vec().into()");
    let already_converted_opt = expr == format!("val.{name}.map(|v| v.to_vec().into())");
    if already_converted_non_opt || already_converted_opt {
        conversion.to_string()
    } else if optional {
        format!("{name}: {expr}.map(|v| v.to_vec().into())")
    } else if expr == format!("val.{name}") {
        format!("{name}: val.{name}.to_vec().into()")
    } else {
        conversion.to_string()
    }
}

/// Rewrite the conversion of `val.{name}` for a core field held in `Arc<Mutex<T>>`: the value is
/// cloned out under the lock, and `conversion` then applies to it as it would to a plain `T`.
fn arc_mutex_from_core(conversion: &str, name: &str, optional: bool) -> String {
    let Some(expr) = conversion.strip_prefix(&format!("{name}: ")) else {
        return conversion.to_string();
    };
    let source = format!("val.{name}");
    let lock = "lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()";
    if optional {
        // A named payload reads the same whether it is converted by `Into` or by display. ~keep
        if expr == format!("{source}.map(|v| v.to_string())") || expr == format!("{source}.map(Into::into)") {
            return format!("{name}: {source}.map(|v| v.{lock}.into())");
        }
    } else if expr == source || expr == format!("{source}.to_string()") || expr == format!("{source}.into()") {
        return format!("{name}: {source}.{lock}.into()");
    }
    if !expr.contains(&source) {
        return conversion.to_string();
    }
    let locked = if optional {
        format!("{source}.map(|v| v.{lock})")
    } else {
        format!("{source}.{lock}")
    };
    format!(
        "{name}: {{ let locked = {locked}; {} }}",
        expr.replace(&source, "locked")
    )
}

/// Rewrite an `Option<T>` conversion of `val.{name}` for a core field that is `Option<Arc<T>>`.
///
/// Borrowing conversions reach `T` through `as_deref`. A by-value closure or `Into` needs an owned
/// `T`, except for leaves whose conversion only calls `&self` methods, which auto-deref already
/// handles without a clone.
fn clone_out_of_optional_arc(expr: &str, name: &str, ty: &TypeRef) -> String {
    let source = format!("val.{name}");
    if expr == source {
        return format!("{source}.map(|v| (*v).clone().into())");
    }
    if let Some(rest) = expr.strip_prefix(&format!("{source}.as_ref()")) {
        // `ToString::to_string` already accepts `&Arc<T>`; keep that output unchanged.
        if rest == ".map(ToString::to_string)" {
            return expr.to_string();
        }
        return format!("{source}.as_deref(){rest}");
    }
    let leaf = match ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    let borrows = matches!(
        leaf,
        TypeRef::String | TypeRef::Char | TypeRef::Bytes | TypeRef::Path | TypeRef::Duration
    );
    match expr.strip_prefix(&format!("{source}.map(")) {
        Some(rest) if !borrows => format!("{source}.as_deref().cloned().map({rest}"),
        _ => expr.to_string(),
    }
}
