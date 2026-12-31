//! Unknown-key rejection for the `Codable` conformances of `serde(deny_unknown_fields)` enums.

use crate::core::ir::{EnumDef, FieldDef};

/// The wire names serde reads for the fields of a struct variant of `en`.
pub(super) fn wire_names(en: &EnumDef, fields: &[FieldDef]) -> Vec<String> {
    fields
        .iter()
        .map(|field| {
            crate::codegen::naming::wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                en.rename_all_fields.as_deref(),
            )
        })
        .collect()
}

/// The statement rejecting every key of `decoder` outside `allowed`, empty for a lenient enum.
pub(super) fn reject_unknown_keys(en: &EnumDef, indent: &str, decoder: &str, allowed: &[String]) -> String {
    if !en.serde_deny_unknown_fields {
        return String::new();
    }
    let allowed = allowed
        .iter()
        .map(|name| format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ");
    crate::backends::swift::template_env::render(
        "swift_enum_reject_unknown_keys.swift.jinja",
        crate::alef_context! {
            indent => indent,
            decoder => decoder,
            allowed => allowed,
        },
    )
}

/// The private members [`reject_unknown_keys`] calls, empty for a lenient enum.
pub(super) fn members(en: &EnumDef) -> String {
    if !en.serde_deny_unknown_fields {
        return String::new();
    }
    let rendered =
        crate::backends::swift::template_env::render("swift_enum_strict_keys.swift.jinja", crate::alef_context! {});
    format!("{rendered}\n")
}
