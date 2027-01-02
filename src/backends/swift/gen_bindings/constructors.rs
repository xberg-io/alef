use super::dto::swift_field_type;
use super::initializer_defaults::{DefaultNames, argument_default};
use super::zero_arg_default::swift_constructor_default_literal;
use crate::backends::swift::naming::swift_source_ident;
use crate::backends::swift::type_map::SwiftMapper;
use crate::core::ir::{FieldDef, TypeDef, TypeRef};
use anyhow::Context;
use heck::ToLowerCamelCase;
use serde::Serialize;
use std::collections::HashSet;

pub(super) fn parameters(
    owner: &TypeDef,
    mapper: &SwiftMapper,
    fields: &[&FieldDef],
    defaults: Option<DefaultNames<'_>>,
) -> Vec<String> {
    fields
        .iter()
        .map(|field| {
            let name = swift_source_ident(&field.name.to_lower_camel_case());
            let already_optional = matches!(&field.ty, TypeRef::Optional(_));
            let swift_ty = swift_field_type(mapper, &field.ty);
            let optional_suffix = if field.optional && !already_optional { "?" } else { "" };
            let default = match defaults {
                Some(names) => argument_default(owner, field, mapper, names),
                None => field_default(owner, field),
            };
            match default {
                Some(value) => format!("{name}: {swift_ty}{optional_suffix} = {value}"),
                None => format!("{name}: {swift_ty}{optional_suffix}"),
            }
        })
        .collect()
}

fn field_default(owner: &TypeDef, field: &FieldDef) -> Option<String> {
    swift_constructor_default_literal(owner, field)
        .or_else(|| (field.optional || matches!(field.ty, TypeRef::Optional(_))).then(|| "nil".into()))
}

#[derive(Debug, Serialize, PartialEq, Eq)]
pub(super) struct LegacyInitializer {
    params: String,
    args: String,
}

pub(super) fn recorded_initializers(
    owner: &TypeDef,
    fields: &[&FieldDef],
    parameters: &[String],
    untyped: &HashSet<&str>,
) -> anyhow::Result<Vec<LegacyInitializer>> {
    let signatures = std::iter::once(owner.legacy_constructor_fields())
        .filter(|signature| !signature.is_empty())
        .chain(owner.constructor_history().iter().map(Vec::as_slice));
    let mut initializers: Vec<LegacyInitializer> = Vec::new();
    let mut warned = std::collections::HashSet::new();
    for signature in signatures {
        // A recorded signature was captured before a field became unrepresentable. The field is
        // already absent from `fields` (the first-class emitter warned about it), so keeping the
        // name here would fail generation on a signature that can no longer be expressed. ~keep
        for name in signature {
            let typed = fields.iter().any(|field| &field.name == name) && !untyped.contains(name.as_str());
            if !typed && warned.insert(name.as_str()) {
                tracing::warn!(
                    owner = %owner.name,
                    field = %name,
                    "Swift DTO '{}' recorded initializer field '{}' has no typed Swift stored \
                     property; dropping it from the recorded signature",
                    owner.name,
                    name
                );
            }
        }
        if let Some(initializer) = recorded_initializer(owner, signature, fields, parameters, untyped)?
            && !initializers.contains(&initializer)
        {
            initializers.push(initializer);
        }
    }
    Ok(initializers)
}

fn recorded_initializer(
    owner: &TypeDef,
    legacy: &[String],
    fields: &[&FieldDef],
    parameters: &[String],
    untyped: &HashSet<&str>,
) -> anyhow::Result<Option<LegacyInitializer>> {
    // A recorded signature's Swift form never takes an untyped field: it always defaults to nil.
    // The canonical initializer does take one, so it covers only a signature that names every
    // field. ~keep
    let recorded: Vec<&String> = legacy
        .iter()
        .filter(|name| !untyped.contains(name.as_str()) && fields.iter().any(|field| &field.name == *name))
        .collect();
    let named = legacy
        .iter()
        .filter(|name| fields.iter().any(|field| &field.name == *name));
    // A signature recorded as empty is the released `init()`; one emptied by omitted fields is not. ~keep
    let nothing_left = recorded.is_empty() && !legacy.is_empty();
    if nothing_left || named.eq(fields.iter().map(|field| &field.name)) {
        return Ok(None);
    }
    let params = recorded
        .iter()
        .map(|name| {
            let index = fields.iter().position(|field| &field.name == *name).with_context(|| {
                format!(
                    "Swift DTO {} recorded initializer field `{name}` is unavailable",
                    owner.name
                )
            })?;
            parameters.get(index).cloned().with_context(|| {
                format!(
                    "Swift DTO {} recorded initializer parameter `{name}` is unavailable",
                    owner.name
                )
            })
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    let args = fields
        .iter()
        .map(|field| {
            let name = swift_source_ident(&field.name.to_lower_camel_case());
            let value = if recorded.contains(&&field.name) {
                name.clone()
            } else {
                field_default(owner, field).with_context(|| {
                    format!(
                        "Swift DTO {} initializer extension `{}` has no representable Swift default",
                        owner.name, field.name
                    )
                })?
            };
            Ok(format!("{name}: {value}"))
        })
        .collect::<anyhow::Result<Vec<_>>>()?;
    Ok(Some(LegacyInitializer {
        params: params.join(", "),
        args: args.join(", "),
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_recorded_field_omitted_from_the_visible_fields_is_dropped() {
        let mut owner = TypeDef {
            name: "Options".into(),
            ..Default::default()
        };
        owner.version.legacy_constructor_fields = vec!["missing".into()];
        let initializers = recorded_initializers(&owner, &[], &[], &HashSet::new()).unwrap();
        assert!(
            initializers.is_empty(),
            "a signature left with no visible field must not emit an initializer"
        );
    }

    #[test]
    fn a_recorded_empty_signature_emits_the_zero_argument_initializer() {
        let field = FieldDef {
            name: "count".into(),
            optional: true,
            ..Default::default()
        };
        let mut owner = TypeDef {
            name: "Options".into(),
            ..Default::default()
        };
        owner.version.constructor_history = vec![vec![]];
        let parameters = ["count: UInt32? = nil".to_string()];

        let initializers = recorded_initializers(&owner, &[&field], &parameters, &HashSet::new()).unwrap();

        assert_eq!(
            initializers,
            [LegacyInitializer {
                params: String::new(),
                args: "count: nil".into(),
            }]
        );
    }
}
