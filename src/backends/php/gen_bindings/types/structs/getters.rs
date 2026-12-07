use crate::codegen::builder::ImplBuilder;
use crate::codegen::naming::{PublicIdentifierKind, public_host_identifier};
use crate::core::config::Language;
use crate::core::ir::{FieldDef, TypeRef};

pub(super) const JSON_TEXT_EXPR: &str = "serde_json::to_value(v).ok().and_then(|json| match json { serde_json::Value::String(text) => Some(text), other => serde_json::to_string(&other).ok() })";

/// The `(return type, body)` of a byte payload's getter, or `None` for every other field.
///
/// ext-php-rs converts `Vec<u8>` with the generic sequence impl, so a `Bytes` field surfaced as
/// a PHP array of integers (~32 bytes per byte). `Binary<u8>` writes one zend string instead,
/// which is the binary-safe type a `Bytes` field is. Only `TypeRef::Bytes` qualifies: a genuine
/// `Vec<u8>` field on the wire is a numeric array, not a payload. `Option` is preserved because
/// ext-php-rs implements `IntoZval` for `Option<T>`. ~keep
pub(super) fn php_bytes_getter(field: &FieldDef) -> Option<(String, String)> {
    let inner = match &field.ty {
        TypeRef::Optional(inner) => inner.as_ref(),
        other => other,
    };
    if !matches!(inner, TypeRef::Bytes) {
        return None;
    }
    let name = &field.name;
    Some(if field.optional || matches!(field.ty, TypeRef::Optional(_)) {
        (
            "Option<ext_php_rs::binary::Binary<u8>>".to_string(),
            format!("self.{name}.clone().map(ext_php_rs::binary::Binary::new)"),
        )
    } else {
        (
            "ext_php_rs::binary::Binary<u8>".to_string(),
            format!("ext_php_rs::binary::Binary::new(self.{name}.clone())"),
        )
    })
}

pub(super) fn add_php_getter(
    builder: &mut ImplBuilder,
    getter_ident: &str,
    field_name: &str,
    ret: &str,
    body: &str,
    as_property: bool,
) {
    let method = public_host_identifier(
        Language::Php,
        PublicIdentifierKind::Method,
        &format!("get_{field_name}"),
    );
    builder.add_method(&crate::backends::php::template_env::render(
        "php_struct_field_getter.jinja",
        crate::alef_context! {
            getter_ident => getter_ident,
            field_name => field_name,
            return_type => ret,
            body => body,
            as_property => as_property,
            method => method,
        },
    ));
}
