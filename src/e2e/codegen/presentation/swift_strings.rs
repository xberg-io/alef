use crate::e2e::field_access::{FieldResolver, StringyFieldKind};

/// Convert the `RustString` values a bridge-aliased type's getter returns, so a snippet shows
/// the text instead of the name of the bridge class. ~keep
pub(super) fn swift_string_expression(resolver: &FieldResolver, path: &str, expression: String) -> String {
    if !expression.ends_with("()") {
        // A property of an owned DTO. A bridge getter ends in `()` and already returns text.
        if resolver.swift_leaf_is_unit_enum(path) {
            let optional = if resolver.is_optional(path) { "?" } else { "" };
            return format!("{expression}{optional}.rawValue");
        }
        return expression;
    }
    match resolver.swift_leaf_text_shape(path) {
        Some(StringyFieldKind::Plain) => format!("{expression}.toString()"),
        Some(StringyFieldKind::Optional) => format!("{expression}?.toString()"),
        Some(StringyFieldKind::Vec) => format!("{expression}.map {{ $0.as_str().toString() }}"),
        None => expression,
    }
}

/// Whether a converted expression is a Swift optional the path facts may not have reported.
pub(super) fn is_optional_string(expression: &str) -> bool {
    expression.ends_with("?.toString()")
}
