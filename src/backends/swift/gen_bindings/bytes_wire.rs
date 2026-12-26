//! Swift `Data` on the serde wire.
//!
//! serde writes a byte buffer (`Vec<u8>`, `bytes::Bytes`) as an array of numbers. Foundation codes
//! `Data` as a base64 string, which `bytes::Bytes` even accepts and stores as the ASCII bytes of the
//! base64 text. Every generated Codable path therefore converts `Data` through the module-internal
//! `AlefBytes` wire type, whose Codable form is the array serde writes.

use super::dto::swift_field_type;
use crate::backends::swift::type_map::SwiftMapper;
use crate::core::ir::{FieldDef, TypeRef};

/// Name of the generated wire type; `gen_bindings` appends it to a module that refers to it.
pub(super) const WIRE_TYPE: &str = "AlefBytes";

/// The wire type of a `Duration`, appended the same way.
pub(super) const DURATION_WIRE_TYPE: &str = "AlefDuration";

/// Whether Swift's own coding of `ty` differs from what serde writes.
pub(super) fn needs_wire(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes | TypeRef::Duration => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => needs_wire(inner),
        TypeRef::Map(_, value) => needs_wire(value),
        _ => false,
    }
}

/// Whether no custom codec or resolved-away newtype decides what the field writes.
fn is_codec_free(field: &FieldDef) -> bool {
    !field.serde_skip
        && !field.sanitized
        && field.newtype_wrapper.is_none()
        && matches!(field.serde_with.as_deref(), None | Some("serde_bytes"))
}

pub(crate) fn contains_bytes(ty: &TypeRef) -> bool {
    match ty {
        TypeRef::Bytes => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => contains_bytes(inner),
        TypeRef::Map(_, value) => contains_bytes(value),
        _ => false,
    }
}

/// Whether the array-of-numbers wire form is known to be this field's wire form.
///
/// A custom codec (`with`, `serialize_with`, `serde_as`) or a resolved-away newtype can write any
/// shape, so such a field has no typed Swift form. `serde_bytes` writes the same array in JSON.
pub(crate) fn has_plain_wire_form(field: &FieldDef) -> bool {
    !contains_bytes(&field.ty) || is_codec_free(field)
}

/// The declared type of a field, with the extractor's `optional` flag folded in.
fn declared(field_ty: &TypeRef, optional: bool) -> TypeRef {
    if optional && !matches!(field_ty, TypeRef::Optional(_)) {
        TypeRef::Optional(Box::new(field_ty.clone()))
    } else {
        field_ty.clone()
    }
}

fn wire_type(mapper: &SwiftMapper, ty: &TypeRef) -> String {
    match ty {
        TypeRef::Bytes => WIRE_TYPE.to_string(),
        TypeRef::Duration => DURATION_WIRE_TYPE.to_string(),
        TypeRef::Optional(inner) => format!("{}?", wire_type(mapper, inner)),
        TypeRef::Vec(inner) => format!("[{}]", wire_type(mapper, inner)),
        TypeRef::Map(key, value) if needs_wire(value) => {
            format!("[{}: {}]", swift_field_type(mapper, key), wire_type(mapper, value))
        }
        other => swift_field_type(mapper, other),
    }
}

/// The method chain turning a decoded wire value of `ty` into its `Data`-holding form.
fn read_suffix(ty: &TypeRef) -> String {
    if !needs_wire(ty) {
        return String::new();
    }
    match ty {
        TypeRef::Bytes => ".data".to_string(),
        TypeRef::Duration => ".value".to_string(),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => format!(".map {{ $0{} }}", read_suffix(inner)),
        TypeRef::Map(_, value) => format!(".mapValues {{ $0{} }}", read_suffix(value)),
        _ => String::new(),
    }
}

/// `expr`, a value of `ty`, converted to the value the encoder must be handed.
fn write_value(expr: &str, ty: &TypeRef) -> String {
    if !needs_wire(ty) {
        return expr.to_string();
    }
    match ty {
        TypeRef::Bytes => format!("{WIRE_TYPE}({expr})"),
        TypeRef::Duration => format!("{DURATION_WIRE_TYPE}({expr})"),
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => {
            format!("{expr}.map {{ {} }}", write_value("$0", inner))
        }
        TypeRef::Map(_, value) => format!("{expr}.mapValues {{ {} }}", write_value("$0", value)),
        _ => expr.to_string(),
    }
}

/// How one stored value crosses the decoder and encoder.
pub(super) struct WireForm {
    /// The type to decode; unwrapped when the value is optional (`decodeIfPresent`).
    pub(super) decoded: String,
    /// Appended to the decode expression.
    pub(super) read: String,
    ty: TypeRef,
}

impl WireForm {
    /// The wire form of a value declared as `ty`, `optional` marking an extractor-unwrapped `Option`.
    pub(super) fn new(mapper: &SwiftMapper, ty: &TypeRef, optional: bool) -> Self {
        let declared = declared(ty, optional);
        let decoded = match &declared {
            TypeRef::Optional(inner) => wire_type(mapper, inner),
            other => wire_type(mapper, other),
        };
        Self {
            decoded,
            read: read_suffix(&declared),
            ty: declared,
        }
    }

    /// The expression to encode for the value `expr`.
    pub(super) fn write(&self, expr: &str) -> String {
        write_value(expr, &self.ty)
    }
}

/// The wire form of an enum payload field that holds bytes or durations, or `None` when Swift's own
/// coding of its type is left in place: neither, or a custom codec with no known wire form.
pub(super) fn payload(mapper: &SwiftMapper, field: &FieldDef) -> Option<WireForm> {
    (needs_wire(&field.ty) && is_codec_free(field)).then(|| WireForm::new(mapper, &field.ty, field.optional))
}

/// `(type to decode, decode suffix)` for an untagged payload. `try?` flattens a nested optional,
/// so an optional payload decodes its wrapped wire type.
pub(super) fn untagged_decode(mapper: &SwiftMapper, field: &FieldDef, plain: String) -> (String, String) {
    if payload(mapper, field).is_none() {
        return (plain, String::new());
    }
    let inner = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    let wire = WireForm::new(mapper, inner, false);
    (wire.decoded, wire.read)
}

/// `(type to decode, decode suffix, expression to encode for `value`)` for an enum payload field,
/// `plain` being the type to decode when it needs no conversion.
pub(super) fn payload_parts(
    mapper: &SwiftMapper,
    field: &FieldDef,
    plain: String,
    value: &str,
) -> (String, String, String) {
    match payload(mapper, field) {
        Some(wire) => {
            let encoded = wire.write(value);
            (wire.decoded, wire.read, encoded)
        }
        None => (plain, String::new(), value.to_string()),
    }
}

/// The declarations of the wire types `body` refers to.
pub(super) fn declarations(body: &str) -> String {
    [
        (WIRE_TYPE, "swift_bytes_wire_type.swift.jinja"),
        (DURATION_WIRE_TYPE, "swift_duration_wire_type.swift.jinja"),
    ]
    .into_iter()
    .filter(|(name, _)| body.contains(name))
    .map(|(_, template)| crate::backends::swift::template_env::render(template, crate::alef_context! {}))
    .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes() -> TypeRef {
        TypeRef::Bytes
    }

    #[test]
    fn nested_containers_convert_at_the_leaf() {
        let ty = TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Vec(Box::new(bytes()))));
        let wire = WireForm::new(&SwiftMapper, &ty, true);
        assert_eq!(wire.decoded, "[String: [AlefBytes]]");
        assert_eq!(wire.read, ".map { $0.mapValues { $0.map { $0.data } } }");
        assert_eq!(wire.write("x"), "x.map { $0.mapValues { $0.map { AlefBytes($0) } } }");
    }

    #[test]
    fn an_untagged_optional_payload_decodes_its_wrapped_wire_type() {
        let field = FieldDef {
            name: "data".into(),
            ty: bytes(),
            optional: true,
            ..Default::default()
        };
        let decode = untagged_decode(&SwiftMapper, &field, "Data?".into());
        assert_eq!(decode, ("AlefBytes".to_string(), ".data".to_string()));
    }

    #[test]
    fn a_value_without_bytes_is_untouched() {
        let wire = WireForm::new(&SwiftMapper, &TypeRef::Vec(Box::new(TypeRef::String)), false);
        assert_eq!(wire.decoded, "[String]");
        assert_eq!(wire.read, "");
        assert_eq!(wire.write("x"), "x");
    }

    #[test]
    fn a_custom_codec_or_newtype_has_no_plain_wire_form() {
        let plain = FieldDef {
            name: "data".into(),
            ty: bytes(),
            ..Default::default()
        };
        assert!(has_plain_wire_form(&plain));
        let coded = FieldDef {
            serde_with: Some("base64".into()),
            ..plain.clone()
        };
        assert!(!has_plain_wire_form(&coded));
        let wrapped = FieldDef {
            newtype_wrapper: Some("Blob".into()),
            ..plain
        };
        assert!(!has_plain_wire_form(&wrapped));
    }
}
