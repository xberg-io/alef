//! The values of a core error's methods on the Kotlin/Native error classes, read from the
//! `{prefix}_last_error_<method>` getters the C ABI exports.

use crate::backends::kotlin::gen_bindings::{interpolate_error_message_template, kotlin_field_name, to_lower_camel};
use crate::codegen::c_consumer;
use crate::codegen::error_gen::{LastErrorField, LastErrorFieldKind, last_error_field_kind};
use crate::core::ir::{ErrorDef, ErrorVariant, PrimitiveType, TypeRef};

/// One property of a sealed error class.
pub(super) struct ErrorProperty {
    /// The Rust method.
    method: String,
    pub(super) name: String,
    pub(super) ty: &'static str,
    pub(super) default: &'static str,
    kind: LastErrorFieldKind,
    optional: bool,
}

/// The properties of `error`: its methods the C ABI carries. `captured` holds the getters of all
/// errors; a method whose getter another error declared with another type has none.
pub(super) fn properties(error: &ErrorDef, captured: &[LastErrorField]) -> Vec<ErrorProperty> {
    error
        .methods
        .iter()
        .filter(|method| !method.sanitized)
        .filter_map(|method| {
            let kind = last_error_field_kind(method)?;
            captured
                .iter()
                .any(|field| field.name == method.name && field.kind == kind)
                .then_some((method, kind))
        })
        .map(|(method, kind)| {
            let optional = matches!(method.return_type, TypeRef::Optional(_));
            let (ty, default) = kotlin_type(&kind, optional);
            let mut name = to_lower_camel(&method.name);
            // `Throwable` already has these.
            if name == "message" || name == "cause" {
                name.push_str("Value");
            }
            ErrorProperty {
                method: method.name.clone(),
                name,
                ty,
                default,
                kind,
                optional,
            }
        })
        .collect()
}

fn kotlin_type(kind: &LastErrorFieldKind, optional: bool) -> (&'static str, &'static str) {
    let LastErrorFieldKind::Scalar(primitive) = kind else {
        return match kind {
            LastErrorFieldKind::DurationMillis if optional => ("kotlin.time.Duration?", "null"),
            LastErrorFieldKind::DurationMillis => ("kotlin.time.Duration", "kotlin.time.Duration.ZERO"),
            _ => ("String", "\"\""),
        };
    };
    match primitive {
        PrimitiveType::Bool => ("Boolean", "false"),
        PrimitiveType::I8 => ("Byte", "0"),
        PrimitiveType::U8 | PrimitiveType::I16 => ("Short", "0"),
        PrimitiveType::U16 | PrimitiveType::I32 => ("Int", "0"),
        PrimitiveType::F32 => ("Float", "0.0f"),
        PrimitiveType::F64 => ("Double", "0.0"),
        _ => ("Long", "0L"),
    }
}

/// The statement that sets `property` of the error `it` from the C ABI.
pub(super) fn assignment(property: &ErrorProperty, prefix: &str) -> String {
    let call = format!("{}()", c_consumer::last_error_field_symbol(prefix, &property.method));
    let value = match &property.kind {
        LastErrorFieldKind::Text => format!("{call}?.toKString() ?: \"\""),
        LastErrorFieldKind::DurationMillis => {
            let absent = if property.optional {
                "null"
            } else {
                "kotlin.time.Duration.ZERO"
            };
            format!(
                "{call}.let {{ ms -> if (ms < 0) {absent} else \
                 with(kotlin.time.Duration.Companion) {{ ms.milliseconds }} }}"
            )
        }
        LastErrorFieldKind::Scalar(primitive) => match primitive {
            PrimitiveType::U8 => format!("{call}.toShort()"),
            PrimitiveType::U16 => format!("{call}.toInt()"),
            PrimitiveType::U32 => format!("{call}.toLong()"),
            PrimitiveType::U64 => format!("{call}.coerceAtMost(Long.MAX_VALUE.toULong()).toLong()"),
            _ => call,
        },
    };
    format!("it.{} = {value}", property.name)
}

/// The constructor property name of each field of `variant`. A field gives way to `Throwable.cause`
/// and to a method's value of the same name.
pub(super) fn field_names(variant: &ErrorVariant, properties: &[ErrorProperty]) -> Vec<String> {
    variant
        .fields
        .iter()
        .enumerate()
        .map(|(index, field)| {
            let mut name = kotlin_field_name(&field.name, index);
            if name == "cause" {
                name.push_str("Value");
            }
            if properties.iter().any(|property| property.name == name) {
                name.push_str("Value");
            }
            name
        })
        .collect()
}

/// The message of `variant` as a Kotlin string template over its constructor properties, `names`.
pub(super) fn message(variant: &ErrorVariant, names: &[String]) -> String {
    let template = variant.message_template.as_deref().unwrap_or(&variant.name);
    let fields = if variant.is_unit { &[][..] } else { &variant.fields };
    interpolate_error_message_template(template, fields, names)
}
