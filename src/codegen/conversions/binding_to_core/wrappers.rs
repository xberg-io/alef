use crate::core::ir::{CoreWrapper, FieldDef, TypeRef};

/// Apply CoreWrapper transformations to a binding→core conversion expression.
/// Wraps the value expression with Arc::new(), .into() for Cow, etc.
pub fn apply_core_wrapper_to_core(
    conversion: &str,
    name: &str,
    core_wrapper: &CoreWrapper,
    vec_inner_core_wrapper: &CoreWrapper,
    optional: bool,
) -> String {
    if *vec_inner_core_wrapper == CoreWrapper::Arc {
        return conversion
            .replace(
                ".map(Into::into).collect()",
                ".map(|v| std::sync::Arc::new(v.into())).collect()",
            )
            .replace(
                "map(|v| v.into_iter().map(Into::into)",
                "map(|v| v.into_iter().map(|v| std::sync::Arc::new(v.into()))",
            )
            .replace(
                ".into_iter().collect()",
                ".into_iter().map(std::sync::Arc::new).collect()",
            );
    }

    if matches!(core_wrapper, CoreWrapper::None | CoreWrapper::StaticStr) {
        return conversion.to_string();
    }
    let Some(expr) = conversion.strip_prefix(&format!("{name}: ")) else {
        return conversion.to_string();
    };
    match core_wrapper {
        CoreWrapper::None | CoreWrapper::StaticStr => conversion.to_string(),
        CoreWrapper::Cow | CoreWrapper::Box => cow_or_box_to_core(conversion, name, expr, optional),
        CoreWrapper::Arc => arc_to_core(conversion, name, expr, optional),
        CoreWrapper::Bytes => bytes_to_core(conversion, name, expr, optional),
        CoreWrapper::ArcMutex => arc_mutex_to_core(name, expr, optional),
    }
}

fn cow_or_box_to_core(conversion: &str, name: &str, expr: &str, optional: bool) -> String {
    if optional {
        format!("{name}: {expr}.map(Into::into)")
    } else if expr == format!("val.{name}") {
        format!("{name}: val.{name}.into()")
    } else if expr == "Default::default()" {
        conversion.to_string()
    } else {
        format!("{name}: ({expr}).into()")
    }
}

fn arc_to_core(conversion: &str, name: &str, expr: &str, optional: bool) -> String {
    if expr == "Default::default()" {
        conversion.to_string()
    } else if optional {
        // Bare function reference instead of `|v| std::sync::Arc::new(v)`: the
        // closure's body is exactly a single by-value call matching its own
        // parameter, which is what `clippy::redundant_closure` flags. ~keep
        format!("{name}: {expr}.map(std::sync::Arc::new)")
    } else {
        format!("{name}: std::sync::Arc::new({expr})")
    }
}

fn bytes_to_core(conversion: &str, name: &str, expr: &str, optional: bool) -> String {
    // An owned binding payload (`JsBytes` or a `Vec<u8>`) moves through `Vec<u8>` into
    // `Bytes`: `Vec::<u8>::from` takes it by value instead of copying, and the outer
    // `.into()` is what the core field's `Bytes` type needs. `From<T> for T` makes the
    // identity case a no-op. ~keep
    if expr == format!("val.{name}.into()") {
        return format!("{name}: Vec::<u8>::from(val.{name}).into()");
    }
    if expr
        .strip_prefix(&format!("val.{name}"))
        .is_some_and(|suffix| suffix == ".map(Into::into)")
    {
        return format!("{name}: val.{name}.map(|v| Vec::<u8>::from(v).into())");
    }
    let already_converted_non_opt = expr == format!("val.{name}.to_vec().into()");
    let already_converted_opt = expr
        .strip_prefix(&format!("val.{name}"))
        .map(|s| s == ".map(|v| v.to_vec().into())")
        .unwrap_or(false);
    if already_converted_non_opt || already_converted_opt {
        conversion.to_string()
    } else {
        cow_or_box_to_core(conversion, name, expr, optional)
    }
}

fn arc_mutex_to_core(name: &str, expr: &str, optional: bool) -> String {
    // A named payload arrives already converted; a second `.into()` cannot infer its type. ~keep
    if optional && expr == format!("val.{name}.map(Into::into)") {
        format!("{name}: {expr}.map(|v| std::sync::Arc::new(std::sync::Mutex::new(v)))")
    } else if optional {
        format!("{name}: {expr}.map(|v| std::sync::Arc::new(std::sync::Mutex::new(v.into())))")
    } else if expr == format!("val.{name}") || expr == format!("val.{name}.into()") {
        format!("{name}: std::sync::Arc::new(std::sync::Mutex::new(val.{name}.into()))")
    } else {
        format!("{name}: std::sync::Arc::new(std::sync::Mutex::new(({expr}).into()))")
    }
}

/// Add the `Arc` layers of a core field to a `self.{name}.clone()` conversion, as written into the
/// `core_self` literal that delegated methods build.
pub(crate) fn wrap_self_field_in_arc(expr: String, field: &FieldDef) -> String {
    let name = &field.name;
    let source = format!("self.{name}.clone()");
    let leaf = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    if field.vec_inner_core_wrapper == CoreWrapper::Arc {
        let TypeRef::Vec(element) = leaf else {
            return expr;
        };
        let wrap = match element.as_ref() {
            TypeRef::Named(_) => "|v| std::sync::Arc::new(v.into())",
            TypeRef::Bytes => "|v| std::sync::Arc::new(Vec::<u8>::from(v).into())",
            _ => "std::sync::Arc::new",
        };
        return match (expr == source, field.optional) {
            (true, true) => format!("{source}.map(|v| v.into_iter().map({wrap}).collect())"),
            (true, false) => format!("{source}.into_iter().map({wrap}).collect()"),
            (false, _) => expr.replace("map(Into::into).collect()", &format!("map({wrap}).collect()")),
        };
    }
    if field.core_wrapper != CoreWrapper::Arc {
        return expr;
    }
    let inner = match (leaf, field.optional) {
        (TypeRef::Bytes, true) => format!("{source}.map(|v| Vec::<u8>::from(v).into())"),
        (TypeRef::Bytes, false) => format!("Vec::<u8>::from({source}).into()"),
        _ => expr,
    };
    if field.optional {
        format!("{inner}.map(std::sync::Arc::new)")
    } else {
        format!("std::sync::Arc::new({inner})")
    }
}
