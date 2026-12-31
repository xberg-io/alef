//! Unknown-key rejection and field aliases for the `Codable` conformances of data enums.

use crate::core::ir::{EnumDef, EnumVariant, FieldDef, TypeRef};

/// Every key serde reads for the fields of a struct variant of `en`, aliases included.
pub(super) fn accepted_names(en: &EnumDef, variant: &EnumVariant) -> Vec<String> {
    variant
        .fields
        .iter()
        .flat_map(|field| field_names(en, variant, field))
        .collect()
}

/// The keys serde reads for `field`: its wire name, then its aliases.
fn field_names(en: &EnumDef, variant: &EnumVariant, field: &FieldDef) -> Vec<String> {
    let wire = crate::codegen::naming::wire_field_name(
        &field.name,
        field.serde_rename.as_deref(),
        en.rename_all_fields.as_deref(),
    );
    let aliases = en
        .serde_variant_field_aliases
        .get(&variant.name)
        .and_then(|fields| fields.get(&field.name));
    std::iter::once(wire)
        .chain(aliases.into_iter().flatten().cloned())
        .collect()
}

/// `names` as the elements of a Swift string array literal.
fn literals(names: &[String]) -> String {
    names
        .iter()
        .map(|name| format!("\"{}\"", name.replace('\\', "\\\\").replace('"', "\\\"")))
        .collect::<Vec<_>>()
        .join(", ")
}

/// The expression decoding a field declared with aliases from `decoder`, or `None` when its wire
/// name is the only key and the caller's keyed decode already reads it.
pub(super) fn decode_aliased(
    en: &EnumDef,
    variant: &EnumVariant,
    field: &FieldDef,
    decoder: &str,
    swift_type: &str,
) -> Option<String> {
    let names = field_names(en, variant, field);
    if names.len() == 1 {
        return None;
    }
    let optional = field.optional || matches!(field.ty, TypeRef::Optional(_));
    let method = if optional {
        "__alefDecodeIfPresent"
    } else {
        "__alefDecode"
    };
    Some(format!(
        "try Self.{method}({swift_type}.self, in: {decoder}, names: [{}])",
        literals(&names)
    ))
}

/// The statement rejecting every key of `decoder` outside `allowed`, empty for a lenient enum.
pub(super) fn reject_unknown_keys(en: &EnumDef, indent: &str, decoder: &str, allowed: &[String]) -> String {
    if !en.serde_deny_unknown_fields {
        return String::new();
    }
    crate::backends::swift::template_env::render(
        "swift_enum_reject_unknown_keys.swift.jinja",
        crate::alef_context! {
            indent => indent,
            decoder => decoder,
            allowed => literals(allowed),
        },
    )
}

/// The private members [`reject_unknown_keys`] and [`decode_aliased`] call, empty when `en`
/// needs neither.
pub(super) fn members(en: &EnumDef) -> String {
    let aliased = !en.serde_variant_field_aliases.is_empty();
    if !en.serde_deny_unknown_fields && !aliased {
        return String::new();
    }
    [
        (true, "swift_enum_strict_keys.swift.jinja"),
        (en.serde_deny_unknown_fields, "swift_enum_reject_function.swift.jinja"),
        (aliased, "swift_enum_alias_decode.swift.jinja"),
    ]
    .into_iter()
    .filter(|(needed, _)| *needed)
    .map(|(_, template)| {
        let member = crate::backends::swift::template_env::render(template, crate::alef_context! {});
        format!("{}\n\n", member.trim_end())
    })
    .collect()
}
