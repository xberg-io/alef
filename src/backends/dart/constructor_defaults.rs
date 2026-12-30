use super::field_defaults::Surface;
use crate::backends::dart::type_map::dart_primitive_is_bigint;
use crate::codegen::naming::{dart_value_identifier, pascal_to_camel};
use crate::core::ir::{DefaultValue, FieldDef, PrimitiveType, TypeRef};

/// The Dart constant a recorded constructor extension defaults to on `surface`, or `None` when Dart
/// has none: `BigInt`, `Uint8List` and FRB's typed lists have no constant constructor.
pub(super) fn literal(field: &FieldDef, surface: Surface) -> Option<String> {
    let value = field.typed_default.as_ref()?;
    let (ty, optional) = match &field.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, field.optional),
    };
    if field.optional && matches!(value, DefaultValue::Empty | DefaultValue::None) {
        return Some("null".into());
    }
    // A `dart:ffi` factory cannot tell an omitted nullable argument from `null`, so an optional
    // `BigInt` takes no fallback that would replace an explicit `null`. ~keep
    let big_int = matches!(ty, TypeRef::Primitive(primitive) if dart_primitive_is_bigint(primitive));
    if surface == Surface::Ffi && optional && big_int {
        return Some("null".into());
    }
    render(&field.ty, value, surface)
}

/// The expression a constructor falls back to for a `BigInt` argument, which has no constant form.
pub(super) fn fallback(field: &FieldDef, surface: Surface) -> Option<String> {
    let ty = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        ty => ty,
    };
    if literal(field, surface).is_some()
        || !matches!(ty, TypeRef::Primitive(primitive) if dart_primitive_is_bigint(primitive))
    {
        return None;
    }
    match field.typed_default.as_ref()? {
        DefaultValue::IntLiteral(value) => Some(super::field_defaults::big_int(*value)),
        DefaultValue::Empty => Some("BigInt.zero".into()),
        _ => None,
    }
}

fn render(ty: &TypeRef, value: &DefaultValue, surface: Surface) -> Option<String> {
    if let TypeRef::Optional(inner) = ty
        && !matches!(value, DefaultValue::None | DefaultValue::Empty)
    {
        return render(inner, value, surface);
    }
    let big_int = matches!(ty, TypeRef::Primitive(primitive) if dart_primitive_is_bigint(primitive));
    let typed_list = match ty {
        TypeRef::Bytes => true,
        TypeRef::Vec(element) => !surface.is_plain_list(element),
        _ => false,
    };
    if typed_list || (big_int && matches!(value, DefaultValue::IntLiteral(_) | DefaultValue::Empty)) {
        return None;
    }
    if *ty == TypeRef::Duration && surface == Surface::Ffi {
        return match value {
            DefaultValue::IntLiteral(millis) => Some(format!("const Duration(milliseconds: {millis})")),
            DefaultValue::Empty => Some("Duration.zero".into()),
            _ => None,
        };
    }
    match value {
        DefaultValue::BoolLiteral(value) => Some(value.to_string()),
        DefaultValue::StringLiteral(_) => string_literal(value),
        DefaultValue::IntLiteral(value) => Some(value.to_string()),
        DefaultValue::FloatLiteral(value) => crate::codegen::shared::float_literal_digits(*value),
        DefaultValue::None => Some("null".into()),
        DefaultValue::EnumVariant(variant) => Some(format!(
            "{}.{}",
            match ty {
                TypeRef::Named(name) => name.as_str(),
                _ => return None,
            },
            dart_value_identifier(&pascal_to_camel(variant))
        )),
        DefaultValue::ListLiteral(items) => {
            let TypeRef::Vec(element) = ty else { return None };
            let values = items
                .iter()
                .map(|item| render(element, item, surface))
                .collect::<Option<Vec<_>>>()?;
            Some(format!("const [{}]", values.join(", ")))
        }
        DefaultValue::Empty => Some(
            match ty {
                TypeRef::Primitive(PrimitiveType::Bool) => "false",
                TypeRef::Primitive(PrimitiveType::F32 | PrimitiveType::F64) => "0.0",
                TypeRef::Primitive(_) | TypeRef::Duration => "0",
                TypeRef::String | TypeRef::Path => "\"\"",
                TypeRef::Vec(_) => "const []",
                TypeRef::Map(_, _) => "const {}",
                TypeRef::Optional(_) => "null",
                _ => return None,
            }
            .into(),
        ),
        _ => None,
    }
}

/// A Dart string literal. `~` is escaped so a marker comment cannot smuggle `~keep`.
pub(super) fn string_literal(value: &DefaultValue) -> Option<String> {
    let DefaultValue::StringLiteral(value) = value else {
        return None;
    };
    Some(
        serde_json::to_string(value)
            .ok()?
            .replace('$', "\\$")
            .replace('~', "\\u007e"),
    )
}

pub(super) fn frb_literal(field: &FieldDef) -> Option<String> {
    match field.typed_default.as_ref()? {
        DefaultValue::BoolLiteral(value) => Some(value.to_string()),
        DefaultValue::Empty if !field.optional && field.ty == TypeRef::Primitive(PrimitiveType::Bool) => {
            Some("false".into())
        }
        _ => None,
    }
}

pub(super) fn validate(api: &crate::core::ir::ApiSurface, surface: Surface) -> anyhow::Result<()> {
    for owner in &api.types {
        for field in crate::codegen::shared::binding_fields(&owner.fields) {
            if owner.is_constructor_extension(field) {
                anyhow::ensure!(
                    literal(field, surface).is_some() || fallback(field, surface).is_some(),
                    "Dart cannot render constructor default for {}.{} ({:?})",
                    owner.name,
                    field.name,
                    field.ty
                );
            }
        }
    }
    Ok(())
}
