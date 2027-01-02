//! Arguments PHP holds as text where the core takes another type: characters, JSON values, and
//! characters, paths and JSON values inside a list.

use crate::codegen::generators::binding_helpers::element_argument;
use crate::core::ir::{ParamDef, TypeRef};

/// Whether `ty` holds a character, or a path or JSON value inside a list.
pub(crate) fn holds_text_element(ty: &TypeRef, in_list: bool) -> bool {
    match ty {
        TypeRef::Char => true,
        TypeRef::Path | TypeRef::Json => in_list,
        TypeRef::Optional(inner) => holds_text_element(inner, in_list),
        TypeRef::Vec(inner) => holds_text_element(inner, true),
        _ => false,
    }
}

/// The argument for a character or a list of characters, paths or JSON values.
pub(crate) fn text_element_argument(p: &ParamDef, php_name: &str) -> Option<String> {
    if !holds_text_element(&p.ty, false) {
        return None;
    }
    let mut renamed = p.clone();
    renamed.name = php_name.to_string();
    element_argument(&renamed, false, Default::default())
}

/// The argument for a `Json` parameter, lent when the core borrows it.
pub(crate) fn json_argument(p: &ParamDef, php_name: &str) -> String {
    let decoded = super::params::php_json_decode_expr(php_name, &p.name, p.optional);
    match (p.is_ref, p.optional) {
        (false, _) => decoded,
        (true, false) => format!("&{decoded}"),
        (true, true) => format!("{decoded}.as_ref()"),
    }
}

/// The type of a list of JSON values as PHP passes it: each value as its text.
pub(crate) fn json_list_as_text(ty: &TypeRef) -> Option<TypeRef> {
    match ty {
        TypeRef::Vec(inner) => match inner.as_ref() {
            TypeRef::Json => Some(TypeRef::Vec(Box::new(TypeRef::String))),
            other => json_list_as_text(other).map(|element| TypeRef::Vec(Box::new(element))),
        },
        _ => None,
    }
}

/// Report a method the PHP binding does not declare.
pub(crate) fn warn_omitted(type_name: &str, method: &str, reason: &str) {
    tracing::warn!("{type_name}.{method} is not bound for PHP: {reason}");
}
