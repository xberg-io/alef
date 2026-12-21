//! Literals for a node enum the binding takes as a plain `serde_json::Value`.
//!
//! An internally tagged enum whose payloads all flatten (a chat message list, say) has no
//! `#[napi]` type: the binding deserializes the raw object. Its `.d.ts` union still declares the
//! payload members in camelCase, so copying the fixture's serde keys through fails `tsc`.

use super::*;

/// The literal for `value`, keyed and valued the way the `.d.ts` union declares it. `None` for
/// every other passthrough enum shape, whose wire value must reach the binding unchanged.
#[allow(clippy::too_many_arguments)]
pub(super) fn tagged_literal(
    value: &serde_json::Value,
    enum_def: &EnumDef,
    enum_fields: &std::collections::HashMap<String, String>,
    docs_files: &[crate::e2e::fixture::FixtureDocsFileInput],
    pointer: &str,
    type_defs: &[TypeDef],
    enums: &[EnumDef],
    referenced_enums: &mut std::collections::BTreeSet<String>,
) -> Option<String> {
    if !crate::backends::napi::is_fully_flattened_internal_enum(enum_def, type_defs) {
        return None;
    }
    let tag = enum_def.serde_tag.as_deref()?;
    let object = value.as_object()?;
    let tag_value = object.get(tag)?;
    let variant = enum_def.variants.iter().find(|variant| {
        tag_value.as_str()
            == Some(&crate::codegen::naming::wire_variant_value(
                &variant.name,
                variant.serde_rename.as_deref(),
                enum_def.serde_rename_all.as_deref(),
            ))
    })?;
    let payload_type = variant.fields.first().map(|field| &field.ty);
    let mut render = |members: serde_json::Map<String, serde_json::Value>| {
        let literal = node_value_expression(
            &serde_json::Value::Object(members),
            "",
            enum_fields,
            docs_files,
            pointer,
            payload_type,
            type_defs,
            enums,
            None,
            referenced_enums,
        );
        Some(literal.strip_prefix('{')?.strip_suffix('}')?.trim().to_string())
    };
    // The tag keeps its place among the members, which are rendered in two runs around it.
    let before = object.iter().take_while(|(key, _)| *key != tag);
    let after = object.iter().skip_while(|(key, _)| *key != tag).skip(1);
    let tag_entry = format!(
        "{}: {}",
        js_object_key(&crate::codegen::json_wire_types::js_tag_key(enum_def)),
        json_to_js(tag_value)
    );
    let entries = [
        render(before.map(|(key, value)| (key.clone(), value.clone())).collect())?,
        tag_entry,
        render(after.map(|(key, value)| (key.clone(), value.clone())).collect())?,
    ];
    let entries: Vec<String> = entries.into_iter().filter(|entry| !entry.is_empty()).collect();
    Some(format!("{{ {} }}", entries.join(", ")))
}
