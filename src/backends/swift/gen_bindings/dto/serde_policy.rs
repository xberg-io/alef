use std::collections::HashSet;

use heck::ToSnakeCase;

use crate::codegen::conversions::private_state_is_unserialized;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};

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
            .filter(|attribute| attribute.as_str() != "skip" || !skips_a_field(ty))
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

/// Whether a field the extractor recorded, public or private, explains a `skip` attribute.
pub(super) fn skips_a_field(ty: &TypeDef) -> bool {
    ty.fields.iter().chain(&ty.private_fields).any(|field| field.serde_skip)
}

/// The `Option` fields whose key Rust requires even for `None`: serde only tolerates a missing
/// `Option` when it chooses the codec itself or the field has a default.
pub(super) fn explicit_null_fields(ty: &TypeDef) -> HashSet<&str> {
    let deserialize_with = ty
        .serde_deserialization
        .unsupported_field_attributes
        .iter()
        .any(|attribute| attribute == "deserialize_with");
    ty.fields
        .iter()
        .filter(|field| !field.serde_skip && !field.serde_flatten)
        .filter(|field| field.optional || matches!(field.ty, TypeRef::Optional(_)))
        .filter(|field| {
            !field
                .default
                .as_deref()
                .is_some_and(|default| default.contains("serde(default"))
        })
        .filter(|field| deserialize_with || field.serde_with.is_some())
        .map(|field| field.name.as_str())
        .collect()
}

/// The Swift forms a `#[serde(flatten)]` field takes. Each can hold any sibling key the struct
/// does not name.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum FlattenShape {
    /// `serde_json::Value`, emitted as a `JSONValue` object.
    Value,
    /// A string-keyed map of `serde_json::Value`, emitted as `[String: JSONValue]`.
    Map,
    /// The same map inside an `Option`.
    OptionalMap,
}

impl FlattenShape {
    pub(super) fn template_name(self) -> &'static str {
        match self {
            Self::Value => "value",
            Self::Map => "map",
            Self::OptionalMap => "optional_map",
        }
    }
}

pub(super) fn flatten_shape(field: &FieldDef) -> Option<FlattenShape> {
    let (ty, optional) = match &field.ty {
        TypeRef::Optional(inner) => (inner.as_ref(), true),
        ty => (ty, field.optional),
    };
    match ty {
        TypeRef::Json if !optional => Some(FlattenShape::Value),
        TypeRef::Map(key, value) if matches!((key.as_ref(), value.as_ref()), (TypeRef::String, TypeRef::Json)) => {
            Some(if optional {
                FlattenShape::OptionalMap
            } else {
                FlattenShape::Map
            })
        }
        _ => None,
    }
}

/// Swift's `Codable` has no flatten attribute, so the bag is merged by hand. Any other type, or an
/// optional `serde_json::Value` whose absence has no distinct encoding, would need a merger alef
/// cannot derive, so refuse rather than emit a struct that silently drops or misplaces keys. ~keep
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
    if flatten_shape(field).is_none() {
        anyhow::bail!(
            "Swift DTO '{}' has a serde(flatten) field '{}' that is neither a required serde_json::Value \
             nor a string-keyed map of serde_json::Value; only those have a Codable flatten representation",
            ty.name,
            field.name
        );
    }
    Ok(())
}

fn validate_exposure(ty: &TypeDef, exclude_fields: &HashSet<String>) -> anyhow::Result<()> {
    if !private_state_is_unserialized(ty)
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
