//! JSON getters for the fields a first-class Swift struct holds as `JSONValue?`.
//!
//! The value is serialized by the owner, so it has exactly the wire form of the field
//! (`serialize_with`, `serde_as`) and the field type needs no serde impl of its own.

use crate::backends::swift::gen_bindings::dto::{FirstClassClassifier, InlineRecursion, untyped_fields};
use crate::core::ir::{ApiSurface, FieldDef, TypeDef};
use std::collections::{HashMap, HashSet};

/// The untyped fields of every first-class struct, by type name, classified exactly as the Swift
/// facade classifies them.
pub(super) fn by_type<'a>(
    api: &'a ApiSurface,
    exclude_types: &HashSet<String>,
    exclude_fields: &HashSet<String>,
    configured_features: &HashSet<&str>,
) -> HashMap<&'a str, Vec<&'a FieldDef>> {
    let classifier = FirstClassClassifier::classify(&api.types, &api.enums, exclude_types);
    let recursion = InlineRecursion::new(api.types.iter().filter(|ty| !exclude_types.contains(&ty.name)));
    api.types
        .iter()
        .map(|ty| {
            let fields = untyped_fields(ty, &classifier, &recursion, exclude_fields, configured_features);
            (ty.name.as_str(), fields)
        })
        .filter(|(_, fields)| !fields.is_empty())
        .collect()
}

/// Declare the getters inside the `extern "Rust"` block that declares the owner type.
pub(super) fn extend_extern_block(block: &mut String, fields: &[&FieldDef]) {
    let Some(end) = block.rfind("    }\n") else {
        return;
    };
    let declarations: String = fields
        .iter()
        .map(|field| {
            crate::backends::swift::template_env::render(
                "extern_fn_getter.jinja",
                crate::alef_context! {
                    name => super::text_projection::json_getter_name(&field.name),
                    return_type => super::bridge_error::result_type("String"),
                },
            )
        })
        .collect();
    block.insert_str(end, &declarations);
}

/// The serializer every getter reads its field through; emitted once per crate.
pub(super) fn picker() -> String {
    crate::backends::swift::template_env::render("untyped_field_picker.rs.jinja", crate::alef_context! {})
}

/// The wrapper `impl` holding the getters, empty when there are none.
pub(super) fn getters(ty: &TypeDef, fields: &[&FieldDef]) -> String {
    if fields.is_empty() {
        return String::new();
    }
    let getters: Vec<_> = fields
        .iter()
        .map(|field| {
            let wire_key = crate::codegen::naming::wire_field_name(
                &field.name,
                field.serde_rename.as_deref(),
                ty.serde_rename_all.as_deref(),
            );
            minijinja::context! {
                getter_name => super::text_projection::json_getter_name(&field.name),
                name => &field.name,
                wire_key => format!("{wire_key:?}"),
            }
        })
        .collect();
    crate::backends::swift::template_env::render(
        "untyped_field_getters.rs.jinja",
        crate::alef_context! {
            type_name => &ty.name,
            cfg => ty.cfg.as_deref(),
            return_type => super::bridge_error::result_type("String"),
            getters => getters,
        },
    )
}

#[cfg(test)]
mod tests {
    //! Runs the emitted picker itself: the template holds no template syntax.

    include!("../templates/untyped_field_picker.rs.jinja");

    #[derive(serde::Serialize)]
    struct Owner {
        /// serde_json cannot write a map with tuple keys.
        unwritable: std::collections::HashMap<(u8, u8), u8>,
        #[serde(serialize_with = "doubled")]
        coded: u32,
        #[serde(flatten)]
        rest: std::collections::BTreeMap<String, u32>,
    }

    fn doubled<S: serde::Serializer>(value: &u32, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_u32(value * 2)
    }

    #[test]
    fn one_unwritable_field_does_not_fail_its_siblings() {
        let owner = Owner {
            unwritable: [((1, 2), 3)].into(),
            coded: 4,
            rest: [("extra".to_string(), 5)].into(),
        };

        assert!(serde_json::to_string(&owner).is_err());
        assert_eq!(alef_field::to_json(&owner, "coded").unwrap(), "8");
        assert_eq!(alef_field::to_json(&owner, "extra").unwrap(), "5");
        assert_eq!(alef_field::to_json(&owner, "absent").unwrap(), "null");
        assert!(alef_field::to_json(&owner, "unwritable").is_err());
    }
}
