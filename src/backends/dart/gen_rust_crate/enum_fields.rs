use super::conversions::{Held, from_frb_cast, map_key_to_core, map_key_to_frb, needs_widening, to_core, to_frb};
use crate::codegen::checked_int::checked_millis_expr;
use crate::core::ir::{CoreWrapper, FieldDef, PrimitiveType, TypeRef};

pub(super) fn enum_variant_field_conv_to_core(binding: &str, field: &FieldDef) -> String {
    if field.sanitized {
        return "Default::default()".to_string();
    } else if let Some(converted) = super::newtype_conversions::enum_to_core(binding, field) {
        return converted;
    }
    if let Some((inner, nested)) = optional_inner(field) {
        let converted = enum_variant_field_conv_to_core("value", &inner);
        let mapped = format!("{binding}.map(|value| {converted})");
        return if nested { format!("{mapped}.map(Some)") } else { mapped };
    }
    match &field.ty {
        TypeRef::Named(_) => match field.core_wrapper {
            CoreWrapper::Arc | CoreWrapper::ArcMutex => crate::codegen::conversions::helpers::wrap_smart_pointer(
                &format!("{binding}.into()"),
                &field.core_wrapper,
            )
            .expect("Arc/ArcMutex always wraps"),
            _ if field.is_boxed => format!("Box::new({binding}.into())"),
            _ => format!("{binding}.into()"),
        },
        TypeRef::String if matches!(field.core_wrapper, CoreWrapper::Cow) => format!("{binding}.into()"),
        TypeRef::String => binding.to_string(),
        TypeRef::Char => format!("{binding}.chars().next().unwrap_or_default()"),
        TypeRef::Path => format!("std::path::PathBuf::from({binding})"),
        TypeRef::Duration => checked_millis_expr(binding, &field.name),
        TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Duration | TypeRef::Path) => {
            let key = map_key_to_core(key, &field.name);
            let value = if matches!(value.as_ref(), TypeRef::Path) {
                "std::path::PathBuf::from(v)".to_string()
            } else {
                checked_millis_expr("v", &field.name)
            };
            format!("{binding}.into_iter().map(|(k, v)| ({key}, {value})).collect()")
        }
        TypeRef::Map(_, _) if needs_widening(&field.ty) => to_core(&field.ty, binding, &field.name),
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Named(_) => {
                let element = match crate::codegen::conversions::helpers::wrap_smart_pointer(
                    "v.into()",
                    &field.vec_inner_core_wrapper,
                ) {
                    Some(wrapped) => format!("|v| {wrapped}"),
                    None => "Into::into".to_string(),
                };
                format!("{binding}.into_iter().map({element}).collect()")
            }
            TypeRef::String => binding.to_string(),
            TypeRef::Bytes => {
                let element = match crate::codegen::conversions::helpers::wrap_smart_pointer(
                    "v.into()",
                    &field.vec_inner_core_wrapper,
                ) {
                    Some(wrapped) => format!("|v| {wrapped}"),
                    None => "Into::into".to_string(),
                };
                format!("{binding}.into_iter().map({element}).collect()")
            }
            TypeRef::Path => format!("{binding}.into_iter().map(std::path::PathBuf::from).collect()"),
            TypeRef::Duration => {
                let element = checked_millis_expr("x", &field.name);
                format!("{binding}.into_iter().map(|x| {element}).collect()")
            }
            TypeRef::Primitive(prim) => {
                let element = from_frb_cast("x", prim, &field.name, "_");
                format!("{binding}.into_iter().map(|x| {element}).collect::<Vec<_>>()")
            }
            _ => format!("{binding}.into_iter().map(|x| x as _).collect::<Vec<_>>()"),
        },
        TypeRef::Primitive(PrimitiveType::Bool) => binding.to_string(),
        TypeRef::Primitive(prim) => {
            let value = from_frb_cast(binding, prim, &field.name, "_");
            match &field.newtype_wrapper {
                Some(wrapper) => format!("{wrapper}({value})"),
                None => value,
            }
        }
        _ => format!("{binding}.into()"),
    }
}

pub(super) fn enum_variant_field_conv(binding: &str, field: &FieldDef, source_crate_name: &str) -> String {
    let _ = source_crate_name;
    if let Some(converted) = super::newtype_conversions::enum_from_core(binding, field) {
        return converted;
    }
    if let Some((inner, nested)) = optional_inner(field) {
        let converted = enum_variant_field_conv("value", &inner, source_crate_name);
        let flatten = if nested { ".flatten()" } else { "" };
        return format!("{binding}{flatten}.map(|value| {converted})");
    }
    if field.sanitized {
        return sanitized_field_expression(binding, &field.ty);
    }
    match &field.ty {
        TypeRef::Named(name) => match field.core_wrapper {
            CoreWrapper::Arc | CoreWrapper::ArcMutex => {
                let unwrapped =
                    crate::codegen::conversions::helpers::unwrap_smart_pointer(binding, &field.core_wrapper)
                        .expect("Arc/ArcMutex always unwraps");
                format!("{name}::from({unwrapped})")
            }
            _ if field.is_boxed => format!("{name}::from(*{binding})"),
            _ => format!("{name}::from({binding})"),
        },
        TypeRef::Vec(inner) => vector_field_expression(binding, inner, &field.vec_inner_core_wrapper),
        TypeRef::String if matches!(field.core_wrapper, CoreWrapper::Cow) => format!("{binding}.into()"),
        TypeRef::String => binding.to_string(),
        TypeRef::Char => format!("{binding}.to_string()"),
        TypeRef::Path => format!("{binding}.to_string_lossy().into_owned()"),
        TypeRef::Duration => format!("{binding}.as_millis().try_into().unwrap_or(i64::MAX)"),
        TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Duration) => {
            let key = map_key_to_frb(key);
            format!(
                "{binding}.into_iter().map(|(k, v)| ({key}, v.as_millis().try_into().unwrap_or(i64::MAX))).collect()"
            )
        }
        TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Path) => {
            let key = map_key_to_frb(key);
            format!("{binding}.into_iter().map(|(k, v)| ({key}, v.to_string_lossy().into_owned())).collect()")
        }
        TypeRef::Json => format!("serde_json::to_string(&{binding}).unwrap_or_default()"),
        TypeRef::Primitive(_) if field.newtype_wrapper.is_some() => format!("{binding}.0 as _"),
        TypeRef::Primitive(_) => format!("{binding} as _"),
        TypeRef::Map(key, value) if matches!(value.as_ref(), TypeRef::Json | TypeRef::Named(_)) => {
            let key = map_key_to_frb(key);
            format!(
                "{binding}.into_iter().map(|(k, v)| ({key}, serde_json::to_string(&v).unwrap_or_default())).collect()"
            )
        }
        TypeRef::Map(_, _) if needs_widening(&field.ty) => format!("{binding}{}", to_frb(&field.ty, "", Held::Owned)),
        TypeRef::Map(_, _) => format!("{binding}.into_iter().map(|(k, v)| (k.into(), v.into())).collect()"),
        _ => binding.to_string(),
    }
}

fn vector_field_expression(binding: &str, inner: &TypeRef, vec_inner_core_wrapper: &CoreWrapper) -> String {
    match inner {
        TypeRef::Named(name) => {
            match crate::codegen::conversions::helpers::unwrap_smart_pointer("v", vec_inner_core_wrapper) {
                Some(unwrapped) => format!("{binding}.into_iter().map(|v| {name}::from({unwrapped})).collect()"),
                None => format!("{binding}.into_iter().map({name}::from).collect()"),
            }
        }
        TypeRef::Primitive(_) => format!("{binding}.into_iter().map(|x| x as _).collect()"),
        TypeRef::Bytes => {
            match crate::codegen::conversions::helpers::unwrap_smart_pointer("v", vec_inner_core_wrapper) {
                Some(unwrapped) => format!("{binding}.into_iter().map(|v| {unwrapped}.into()).collect()"),
                None => format!("{binding}.into_iter().map(Into::into).collect()"),
            }
        }
        TypeRef::String => binding.to_string(),
        TypeRef::Duration => {
            format!("{binding}.into_iter().map(|d| d.as_millis().try_into().unwrap_or(i64::MAX)).collect()")
        }
        TypeRef::Path => format!("{binding}.into_iter().map(|p| p.to_string_lossy().into_owned()).collect()"),
        _ => format!("{binding}.into_iter().map(|s| s.into()).collect()"),
    }
}

fn sanitized_field_expression(binding: &str, ty: &TypeRef) -> String {
    match ty {
        TypeRef::Primitive(_) => format!("{binding} as _"),
        TypeRef::Vec(inner) if matches!(inner.as_ref(), TypeRef::Vec(nested) if matches!(nested.as_ref(), TypeRef::String)) =>
        {
            format!("{binding}.into_iter().map(|(a, b)| vec![a.to_string(), b.to_string()]).collect()")
        }
        TypeRef::Vec(_) => {
            format!("{binding}.into_iter().map(|e| serde_json::to_string(&e).unwrap_or_default()).collect()")
        }
        _ => format!("serde_json::to_string(&{binding}).unwrap_or_default()"),
    }
}

fn optional_inner(field: &FieldDef) -> Option<(FieldDef, bool)> {
    let (ty, nested) = match &field.ty {
        TypeRef::Optional(inner) => (*inner.clone(), field.optional),
        _ if field.optional => (field.ty.clone(), false),
        _ => return None,
    };
    Some((
        FieldDef {
            ty,
            optional: false,
            ..field.clone()
        },
        nested,
    ))
}

#[cfg(test)]
mod arc_variant_tests {
    use super::{enum_variant_field_conv, enum_variant_field_conv_to_core};
    use crate::core::ir::{CoreWrapper, FieldDef, TypeRef};

    fn field(name: &str, ty: TypeRef, optional: bool, core_wrapper: CoreWrapper, vec_inner: CoreWrapper) -> FieldDef {
        FieldDef {
            name: name.to_string(),
            ty,
            optional,
            core_wrapper,
            vec_inner_core_wrapper: vec_inner,
            ..FieldDef::default()
        }
    }

    fn named(optional: bool) -> FieldDef {
        field(
            "result",
            TypeRef::Named("CrawlPageResult".to_string()),
            optional,
            CoreWrapper::Arc,
            CoreWrapper::None,
        )
    }

    fn vec(optional: bool) -> FieldDef {
        field(
            "pages",
            TypeRef::Vec(Box::new(TypeRef::Named("CrawlPageResult".to_string()))),
            optional,
            CoreWrapper::None,
            CoreWrapper::Arc,
        )
    }

    /// binding→core: a `Named` Arc field moves the converted value into a new `Arc`.
    #[test]
    fn arc_variant_field_wraps_the_converted_value() {
        assert_eq!(
            enum_variant_field_conv_to_core("result", &named(false)),
            "std::sync::Arc::new(result.into())"
        );
        assert_eq!(
            enum_variant_field_conv_to_core("result", &named(true)),
            "result.map(|value| std::sync::Arc::new(value.into()))"
        );
    }

    /// core→binding: a `Named` Arc field deref-clones the shared value before converting it.
    #[test]
    fn arc_variant_field_unwraps_the_shared_value() {
        assert_eq!(
            enum_variant_field_conv("result", &named(false), "test_lib"),
            "CrawlPageResult::from((*result).clone())"
        );
        assert_eq!(
            enum_variant_field_conv("result", &named(true), "test_lib"),
            "result.map(|value| CrawlPageResult::from((*value).clone()))"
        );
    }

    /// `Vec<Arc<T>>`: the element wrapper applies per element, in both directions.
    #[test]
    fn vec_of_arc_variant_field_wraps_and_unwraps_each_element() {
        assert_eq!(
            enum_variant_field_conv_to_core("pages", &vec(false)),
            "pages.into_iter().map(|v| std::sync::Arc::new(v.into())).collect()"
        );
        assert_eq!(
            enum_variant_field_conv_to_core("pages", &vec(true)),
            "pages.map(|value| value.into_iter().map(|v| std::sync::Arc::new(v.into())).collect())"
        );
        assert_eq!(
            enum_variant_field_conv("pages", &vec(false), "test_lib"),
            "pages.into_iter().map(|v| CrawlPageResult::from((*v).clone())).collect()"
        );
        assert_eq!(
            enum_variant_field_conv("pages", &vec(true), "test_lib"),
            "pages.map(|value| value.into_iter().map(|v| CrawlPageResult::from((*v).clone())).collect())"
        );
    }

    fn byte_list(optional: bool, vec_inner: CoreWrapper) -> FieldDef {
        field(
            "blobs",
            TypeRef::Vec(Box::new(TypeRef::Bytes)),
            optional,
            CoreWrapper::None,
            vec_inner,
        )
    }

    /// `Vec<Vec<u8>>`, `Vec<Bytes>` and `Vec<Arc<Bytes>>` convert per element in both directions.
    #[test]
    fn byte_list_variant_field_converts_each_element() {
        assert_eq!(
            enum_variant_field_conv_to_core("blobs", &byte_list(false, CoreWrapper::None)),
            "blobs.into_iter().map(Into::into).collect()"
        );
        assert_eq!(
            enum_variant_field_conv_to_core("blobs", &byte_list(true, CoreWrapper::None)),
            "blobs.map(|value| value.into_iter().map(Into::into).collect())"
        );
        assert_eq!(
            enum_variant_field_conv_to_core("blobs", &byte_list(false, CoreWrapper::Arc)),
            "blobs.into_iter().map(|v| std::sync::Arc::new(v.into())).collect()"
        );
        assert_eq!(
            enum_variant_field_conv("blobs", &byte_list(false, CoreWrapper::None), "test_lib"),
            "blobs.into_iter().map(Into::into).collect()"
        );
        assert_eq!(
            enum_variant_field_conv("blobs", &byte_list(false, CoreWrapper::Arc), "test_lib"),
            "blobs.into_iter().map(|v| (*v).clone().into()).collect()"
        );
    }
}
