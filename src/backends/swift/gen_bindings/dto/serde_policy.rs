use std::collections::HashSet;

use heck::ToSnakeCase;

use crate::core::ir::{TypeDef, TypeRef};

pub(super) fn validate(ty: &TypeDef, exclude_fields: &HashSet<String>) -> anyhow::Result<()> {
    validate_flatten(ty)?;
    let policy = &ty.serde_deserialization;
    let deny_unknown_fields = policy.deny_unknown_fields;
    let has_skipped_fields = ty.fields.iter().any(|field| field.serde_skip);
    // A permissive type has no strict-key contract to preserve: aliases are handled by the
    // generated alias decoder, including on a `lenient_serde_types` type whose
    // `deny_unknown_fields` was cleared, and custom input codecs are not a strict-key concern.
    // Only a skipped field still needs the exposure check.
    if !deny_unknown_fields && !has_skipped_fields {
        return Ok(());
    }
    if deny_unknown_fields {
        let unsupported: Vec<_> = policy
            .unsupported_field_attributes
            .iter()
            .filter(|attribute| attribute.as_str() != "skip" || !has_skipped_fields)
            .cloned()
            .collect();
        if !unsupported.is_empty() {
            anyhow::bail!(
                "Swift DTO '{}' cannot preserve serde(deny_unknown_fields) with unsupported {} attributes",
                ty.name,
                unsupported.join(", ")
            );
        }
        if ty.serde_container_conversion.is_present() {
            anyhow::bail!(
                "Swift DTO '{}' has an unsupported strict serde container conversion",
                ty.name
            );
        }
    }
    validate_exposure(ty, exclude_fields)?;
    if deny_unknown_fields && ty.fields.iter().any(|field| field.serde_flatten) {
        anyhow::bail!("Swift DTO '{}' has an unsupported strict serde(flatten) field", ty.name);
    }
    Ok(())
}

/// A `#[serde(flatten)]` field is emitted as a structural Codable field only when it is a
/// required `serde_json::Value`: that is the shape whose Swift form (`JSONValue`) can absorb the
/// sibling keys this struct does not name. Any other type, or an optional value whose absence
/// has no distinct encoding, would need a merger alef cannot derive, so refuse rather than emit a
/// struct that silently drops or misplaces the bag. ~keep
fn validate_flatten(ty: &TypeDef) -> anyhow::Result<()> {
    let mut flattened = ty
        .fields
        .iter()
        .filter(|field| field.serde_flatten && !field.serde_skip && !field.binding_excluded);
    let Some(field) = flattened.next() else {
        return Ok(());
    };
    if flattened.next().is_some() {
        anyhow::bail!("Swift DTO '{}' has more than one serde(flatten) field", ty.name);
    }
    if field.optional || !matches!(field.ty, TypeRef::Json) {
        anyhow::bail!(
            "Swift DTO '{}' has a serde(flatten) field '{}' that is not a required serde_json::Value; \
             only that shape has a Codable flatten representation",
            ty.name,
            field.name
        );
    }
    Ok(())
}

fn validate_exposure(ty: &TypeDef, exclude_fields: &HashSet<String>) -> anyhow::Result<()> {
    if ty.has_private_fields
        || ty.fields.iter().any(|field| {
            !field.serde_skip
                && (field.binding_excluded
                    || exclude_fields.contains(&field.name)
                    || exclude_fields.contains(&format!("{}.{}", ty.name, field.name.to_snake_case())))
        })
    {
        anyhow::bail!(
            "Swift DTO '{}' cannot preserve strict keys with unexposed fields",
            ty.name
        );
    }
    if ty.fields.iter().all(|field| field.serde_skip || field.binding_excluded) {
        anyhow::bail!("Swift DTO '{}' has no representable Codable wire fields", ty.name);
    }
    Ok(())
}

pub(super) fn key_name(public_names: &HashSet<String>) -> String {
    let mut name = "AlefWireKey".to_owned();
    let mut suffix = 0;
    while public_names.contains(&name) {
        suffix += 1;
        name = format!("AlefWireKey{suffix}");
    }
    name
}

pub(super) fn key_type(name: &str) -> String {
    crate::backends::swift::template_env::render(
        "swift_strict_wire_key.swift.jinja",
        crate::alef_context! { wire_key_type => name },
    )
}
