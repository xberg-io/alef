use crate::core::ir::{
    CoreWrapper, FieldDef, NewtypeContainer, NewtypeConversion, NewtypeWrapper, NewtypeWrapperMetadata, TypeRef,
};

pub(super) fn struct_from_core(expr: &str, field: &FieldDef) -> Option<String> {
    // The conversion consumes the value, so a shared one is cloned out of its `Arc` first. ~keep
    let held = match (field.core_wrapper == CoreWrapper::Arc, field.optional) {
        (false, _) => expr.to_string(),
        (true, false) => format!("(*{expr}).clone()"),
        (true, true) => format!("{expr}.map(|value| (*value).clone())"),
    };
    convert_struct_field(&held, field, Direction::FromCore)
}

pub(super) fn struct_to_core(expr: &str, field: &FieldDef) -> Option<String> {
    let converted = convert_struct_field(expr, field, Direction::ToCore)?;
    Some(match (field.core_wrapper == CoreWrapper::Arc, field.optional) {
        (false, _) => converted,
        (true, false) => format!("std::sync::Arc::new({converted})"),
        (true, true) => format!("({converted}).map(std::sync::Arc::new)"),
    })
}

pub(super) fn enum_from_core(expr: &str, field: &FieldDef) -> Option<String> {
    convert_struct_field(expr, field, Direction::FromCore)
}

pub(super) fn enum_to_core(expr: &str, field: &FieldDef) -> Option<String> {
    convert_struct_field(expr, field, Direction::ToCore)
}

/// Convert one core wrapper value of a carried field to its stored leaf.
pub(super) fn wrapper_from_core(expr: &str, wrapper: &str) -> String {
    match explicit_paths(wrapper).as_deref() {
        Some([metadata, ..]) => convert_wrapper(expr, metadata, Direction::FromCore),
        _ => format!("({expr}).0"),
    }
}

/// The inverse of [`wrapper_from_core`].
pub(super) fn wrapper_to_core(expr: &str, wrapper: &str) -> String {
    match explicit_paths(wrapper).as_deref() {
        Some([metadata, ..]) => convert_wrapper(expr, metadata, Direction::ToCore),
        _ => format!("{wrapper}({expr} as _)"),
    }
}

fn explicit_paths(wrapper: &str) -> Option<Vec<NewtypeWrapperMetadata>> {
    let decoded = NewtypeWrapper::decode(wrapper).expect("newtype metadata must be validated before codegen");
    let paths = decoded.explicit_paths();
    (!paths.is_empty()).then(|| paths.to_vec())
}

fn convert_struct_field(expr: &str, field: &FieldDef, direction: Direction) -> Option<String> {
    let wrapper = field.newtype_wrapper.as_deref()?;
    let paths = explicit_paths(wrapper)?;
    if crate::codegen::conversions::helpers::explicit_newtype_covers_non_identity_leaves(
        &field.ty,
        field.optional,
        wrapper,
    ) && !(field.optional && matches!(field.ty, TypeRef::Optional(_)))
    {
        return match direction {
            Direction::FromCore => {
                crate::codegen::conversions::helpers::apply_explicit_field_newtype_from_core(expr, field)
            }
            Direction::ToCore => {
                crate::codegen::conversions::helpers::apply_explicit_field_newtype_to_core(expr, field)
            }
        };
    }
    if field.optional {
        let after_outer = advance_matching(&paths, NewtypeContainer::Optional);
        if let TypeRef::Optional(inner) = &field.ty {
            let after_inner = advance_matching(&after_outer, NewtypeContainer::Optional);
            let converted = convert("value", inner, &after_inner, direction, &field.name);
            return Some(match direction {
                Direction::FromCore => format!("({expr}).flatten().map(|value| {converted})"),
                Direction::ToCore => format!("({expr}).map(|value| {converted}).map(Some)"),
            });
        }
        let converted = convert("value", &field.ty, &after_outer, direction, &field.name);
        Some(format!("({expr}).map(|value| {converted})"))
    } else {
        Some(convert(expr, &field.ty, &paths, direction, &field.name))
    }
}

#[derive(Clone, Copy)]
enum Direction {
    FromCore,
    ToCore,
}

/// `name` is the field or parameter a range check names.
fn convert(expr: &str, ty: &TypeRef, paths: &[NewtypeWrapperMetadata], direction: Direction, name: &str) -> String {
    if paths.is_empty() {
        return fallback(expr, ty, direction, name);
    }
    if let [path] = paths
        && path.containers.is_empty()
    {
        return convert_wrapper(expr, path, direction);
    }
    match ty {
        TypeRef::Optional(inner) => {
            let nested = advance_matching(paths, NewtypeContainer::Optional);
            let converted = convert("value", inner, &nested, direction, name);
            format!("({expr}).map(|value| {converted})")
        }
        TypeRef::Vec(inner) => {
            let nested = advance_matching(paths, NewtypeContainer::Vec);
            let converted = convert("value", inner, &nested, direction, name);
            format!("({expr}).into_iter().map(|value| {converted}).collect::<Vec<_>>()")
        }
        TypeRef::Map(key, value) => {
            let key_paths = advance_matching(paths, NewtypeContainer::MapKey);
            let value_paths = advance_matching(paths, NewtypeContainer::MapValue);
            let key = convert("key", key, &key_paths, direction, name);
            let value = convert("value", value, &value_paths, direction, name);
            format!("({expr}).into_iter().map(|(key, value)| ({key}, {value})).collect()")
        }
        _ => unreachable!("validated explicit newtype paths must end at their wrapped leaf"),
    }
}

fn advance_matching(paths: &[NewtypeWrapperMetadata], expected: NewtypeContainer) -> Vec<NewtypeWrapperMetadata> {
    paths
        .iter()
        .filter_map(|path| {
            let (first, rest) = path.containers.split_first()?;
            (*first == expected).then(|| NewtypeWrapperMetadata {
                rust_path: path.rust_path.clone(),
                conversion: path.conversion.clone(),
                containers: rest.to_vec(),
            })
        })
        .collect()
}

fn convert_wrapper(expr: &str, metadata: &NewtypeWrapperMetadata, direction: Direction) -> String {
    match (&metadata.conversion, direction) {
        (NewtypeConversion::TransparentString { from, .. }, Direction::ToCore) => {
            format!("{}::{from}({expr})", metadata.rust_path)
        }
        (NewtypeConversion::TransparentString { into, .. }, Direction::FromCore) => {
            format!("({expr}).{into}()")
        }
        (NewtypeConversion::TupleField, Direction::ToCore) => format!("{}({expr})", metadata.rust_path),
        (NewtypeConversion::TupleField, Direction::FromCore) => format!("({expr}).0"),
    }
}

pub(super) fn to_core_value(expr: &str, ty: &TypeRef, name: &str) -> String {
    fallback(expr, ty, Direction::ToCore, name)
}

pub(super) fn from_core_value(expr: &str, ty: &TypeRef) -> String {
    fallback(expr, ty, Direction::FromCore, "")
}

fn fallback(expr: &str, ty: &TypeRef, direction: Direction, name: &str) -> String {
    match (direction, ty) {
        (_, TypeRef::Optional(inner)) => {
            let converted = fallback("value", inner, direction, name);
            format!("({expr}).map(|value| {converted})")
        }
        (_, TypeRef::Vec(inner)) => {
            let converted = fallback("value", inner, direction, name);
            format!("({expr}).into_iter().map(|value| {converted}).collect::<Vec<_>>()")
        }
        (_, TypeRef::Map(key, value)) => {
            let key = fallback("key", key, direction, name);
            let value = fallback("value", value, direction, name);
            format!("({expr}).into_iter().map(|(key, value)| ({key}, {value})).collect()")
        }
        (Direction::FromCore, TypeRef::Named(name)) => format!("{name}::from({expr})"),
        (Direction::ToCore, TypeRef::Named(_)) => format!("({expr}).into()"),
        (Direction::FromCore, TypeRef::Json) => format!("serde_json::to_string(&({expr})).unwrap_or_default()"),
        (Direction::ToCore, TypeRef::Json) => format!("serde_json::from_str(&({expr})).unwrap_or_default()"),
        (Direction::FromCore, TypeRef::Char) => format!("({expr}).to_string()"),
        (Direction::ToCore, TypeRef::Char) => format!("({expr}).chars().next().unwrap_or_default()"),
        (Direction::FromCore, TypeRef::Path) => format!("({expr}).to_string_lossy().into_owned()"),
        (Direction::ToCore, TypeRef::Path) => format!("std::path::PathBuf::from({expr})"),
        (Direction::FromCore, TypeRef::Duration) => format!("({expr}).as_millis().try_into().unwrap_or(i64::MAX)"),
        (Direction::ToCore, TypeRef::Duration) => crate::codegen::checked_int::checked_millis_expr(expr, name),
        (Direction::ToCore, TypeRef::Primitive(primitive)) if super::conversions::frb_narrows_integer(primitive) => {
            super::conversions::from_frb_cast(expr, primitive, name, "_")
        }
        (_, TypeRef::Primitive(_)) => format!("({expr}) as _"),
        (_, TypeRef::Bytes) => format!("({expr}).into()"),
        (_, TypeRef::String) => expr.to_string(),
        (_, TypeRef::Unit) => "()".to_string(),
    }
}
