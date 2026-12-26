//! Core-to-binding conversion of a homogeneous integer tuple field.
//!
//! The extractor lowers `(usize, usize)` to a sanitized `Vec<usize>`. The shared conversion casts
//! each element with `as _`, which cannot produce the wrapper the binding declares.

use crate::backends::napi::gen_bindings::{transparent_newtypes, types::napi_field_is_optional};
use crate::backends::napi::type_map::validated_integer_wrapper;
use crate::codegen::conversions::ConversionConfig;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};

/// The wrapper of each element, when `field` is a sanitized tuple of 64-bit integers.
fn element_wrapper(field: &FieldDef) -> Option<&'static str> {
    if !field.sanitized || field.binding_excluded {
        return None;
    }
    let ty = match &field.ty {
        TypeRef::Optional(inner) => inner,
        ty => ty,
    };
    match ty {
        TypeRef::Vec(element) => match element.as_ref() {
            TypeRef::Primitive(primitive) => validated_integer_wrapper(primitive),
            _ => None,
        },
        _ => None,
    }
}

/// Replace the initializer of every such field with one that wraps each element.
pub(super) fn wrap_elements(mut generated: String, typ: &TypeDef, config: &ConversionConfig<'_>) -> String {
    for field in &typ.fields {
        let Some(wrapper) = element_wrapper(field) else {
            continue;
        };
        let nullable = matches!(field.ty, TypeRef::Optional(_));
        let flattened = if field.optional && nullable { ".flatten()" } else { "" };
        let expression = crate::backends::napi::template_env::render(
            "sanitized_tuple_field.rs.jinja",
            crate::alef_context! {
                source => format!("val.{}{flattened}", field.name),
                wrapper => wrapper,
                optional => field.optional || nullable,
                some => !field.optional && !nullable && napi_field_is_optional(field, typ, config.serde_default_enums),
            },
        );
        let binding_name = config.binding_field_name_owned(&typ.name, &field.name);
        generated = transparent_newtypes::replace_field_conversion(generated, &binding_name, expression.trim())
            .unwrap_or_else(|| panic!("missing NAPI container initializer for {}.{}", typ.name, field.name));
    }
    generated
}
