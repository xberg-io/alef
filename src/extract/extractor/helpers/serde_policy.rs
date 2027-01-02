use std::collections::{BTreeMap, BTreeSet};

use crate::core::ir::SerdeDeserializationPolicy;

use super::attributes::{extract_serde_skip, for_each_serde_meta_list};
use super::field_types::{holds_opaque_wrapper, holds_static_borrow, holds_wrapped_value, is_assignable_shape};

fn serde_entries(attrs: &[syn::Attribute]) -> Vec<syn::Meta> {
    let mut entries = Vec::new();
    for_each_serde_meta_list(attrs, |list| {
        if let Ok(values) =
            list.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::Token![,]>::parse_terminated)
        {
            entries.extend(values);
        }
    });
    entries
}

fn unsupported_attribute(meta: &syn::Meta) -> Option<&'static str> {
    for key in ["flatten", "skip", "skip_deserializing", "skip_serializing", "tag"] {
        if meta.path().is_ident(key) {
            return Some(key);
        }
    }
    if matches!(meta, syn::Meta::List(_)) && (meta.path().is_ident("rename") || meta.path().is_ident("rename_all")) {
        return Some("directional rename");
    }
    None
}

fn unsupported_field_attributes(field: &syn::Field, guard_custom_input: bool) -> Vec<&'static str> {
    let skipped = extract_serde_skip(&field.attrs);
    serde_entries(&field.attrs)
        .iter()
        .filter_map(|meta| {
            let custom_input = ["deserialize_with", "with"]
                .into_iter()
                .find(|name| meta.path().is_ident(*name));
            if guard_custom_input && !skipped {
                unsupported_attribute(meta).or(custom_input)
            } else {
                unsupported_attribute(meta)
            }
        })
        .collect()
}

/// Whether a struct or enum carries `#[serde(deny_unknown_fields)]`.
pub(crate) fn has_serde_deny_unknown_fields(attrs: &[syn::Attribute]) -> bool {
    serde_entries(attrs)
        .iter()
        .any(|meta| matches!(meta, syn::Meta::Path(path) if path.is_ident("deny_unknown_fields")))
}

pub(crate) fn extract_serde_deserialization_policy(item: &syn::ItemStruct) -> SerdeDeserializationPolicy {
    let container = serde_entries(&item.attrs);
    let deny_unknown_fields = has_serde_deny_unknown_fields(&item.attrs);
    let field_aliases = extract_field_aliases(item);
    let guard_custom_input = deny_unknown_fields || !field_aliases.is_empty();
    let mut unsupported: BTreeSet<_> = container
        .iter()
        .filter_map(unsupported_attribute)
        .chain(
            item.fields
                .iter()
                .flat_map(|field| unsupported_field_attributes(field, guard_custom_input)),
        )
        .map(str::to_string)
        .collect();
    if item.fields.iter().any(|field| extract_serde_skip(&field.attrs))
        && container
            .iter()
            .any(|meta| matches!(meta, syn::Meta::NameValue(value) if value.path.is_ident("default")))
    {
        unsupported.insert("skipped container default function".to_owned());
    }
    SerdeDeserializationPolicy {
        field_aliases,
        deny_unknown_fields,
        unsupported_field_attributes: unsupported.into_iter().collect(),
        skipped_when_empty: skipped_when_empty(item),
        write_only_fields: write_only_fields(&item.fields),
        custom_deserialize_fields: custom_deserialize_fields(&item.fields),
        static_borrow_fields: fields_where(item, holds_static_borrow),
        unassignable_fields: fields_where(item, |ty| !is_assignable_shape(ty)),
        opaque_fields: fields_where(item, holds_opaque_wrapper),
        wrapped_value_fields: fields_where(item, holds_wrapped_value),
        // Filled once the module's default functions are folded. ~keep
        path_default_values: Default::default(),
        nonzero_newtype_fields: Default::default(),
        derived_default: false,
        deserialize_only: false,
    }
}

fn skipped_when_empty(item: &syn::ItemStruct) -> BTreeSet<String> {
    item.fields
        .iter()
        .filter(|field| {
            serde_entries(&field.attrs).iter().any(|meta| {
                let syn::Meta::NameValue(entry) = meta else {
                    return false;
                };
                entry.path.is_ident("skip_serializing_if") && is_std_is_empty(&entry.value)
            })
        })
        .filter_map(|field| Some(field.ident.as_ref()?.to_string()))
        .collect()
}

/// The fields marked `skip_serializing` alone, a positional one named `_0`, `_1`, ... as in the IR.
fn write_only_fields(fields: &syn::Fields) -> BTreeSet<String> {
    fields
        .iter()
        .enumerate()
        .filter(|(_, field)| {
            serde_entries(&field.attrs)
                .iter()
                .any(|meta| matches!(meta, syn::Meta::Path(path) if path.is_ident("skip_serializing")))
        })
        .map(|(index, field)| {
            field
                .ident
                .as_ref()
                .map_or_else(|| format!("_{index}"), ToString::to_string)
        })
        .collect()
}

/// [`write_only_fields`] of each variant, keyed by variant name.
pub(crate) fn extract_variant_write_only_fields(item: &syn::ItemEnum) -> BTreeMap<String, BTreeSet<String>> {
    item.variants
        .iter()
        .filter_map(|variant| {
            let fields = write_only_fields(&variant.fields);
            (!fields.is_empty()).then(|| (variant.ident.to_string(), fields))
        })
        .collect()
}

fn fields_where(item: &syn::ItemStruct, matches: impl Fn(&syn::Type) -> bool) -> BTreeSet<String> {
    item.fields
        .iter()
        .filter(|field| matches(&field.ty))
        .filter_map(|field| Some(field.ident.as_ref()?.to_string()))
        .collect()
}

fn custom_deserialize_fields(fields: &syn::Fields) -> BTreeSet<String> {
    fields
        .iter()
        .filter(|field| {
            serde_entries(&field.attrs)
                .iter()
                .any(|meta| meta.path().is_ident("deserialize_with"))
        })
        .filter_map(|field| Some(field.ident.as_ref()?.to_string()))
        .collect()
}

/// Whether `value` names `is_empty` of a standard string or collection.
fn is_std_is_empty(value: &syn::Expr) -> bool {
    const OWNERS: [&str; 8] = [
        "String", "str", "Vec", "VecDeque", "HashMap", "BTreeMap", "HashSet", "BTreeSet",
    ];
    let syn::Expr::Lit(syn::ExprLit {
        lit: syn::Lit::Str(path),
        ..
    }) = value
    else {
        return false;
    };
    let path = path.value();
    let mut segments = path.rsplit("::");
    segments.next() == Some("is_empty") && segments.next().is_some_and(|owner| OWNERS.contains(&owner))
}

fn extract_field_aliases(item: &syn::ItemStruct) -> BTreeMap<String, Vec<String>> {
    field_aliases(&item.fields)
}

/// The `alias` names of each struct variant's fields, keyed by variant name.
pub(crate) fn extract_variant_field_aliases(item: &syn::ItemEnum) -> BTreeMap<String, BTreeMap<String, Vec<String>>> {
    item.variants
        .iter()
        .filter_map(|variant| {
            let aliases = field_aliases(&variant.fields);
            (!aliases.is_empty()).then(|| (variant.ident.to_string(), aliases))
        })
        .collect()
}

fn field_aliases(fields: &syn::Fields) -> BTreeMap<String, Vec<String>> {
    fields
        .iter()
        .filter_map(|field| {
            let name = field.ident.as_ref()?.to_string();
            let aliases: Vec<_> = serde_entries(&field.attrs)
                .into_iter()
                .filter_map(|meta| {
                    let syn::Meta::NameValue(value) = meta else { return None };
                    if !value.path.is_ident("alias") {
                        return None;
                    }
                    let syn::Expr::Lit(value) = value.value else {
                        return None;
                    };
                    let syn::Lit::Str(value) = value.lit else { return None };
                    Some(value.value())
                })
                .collect();
            (!aliases.is_empty()).then_some((name, aliases))
        })
        .collect::<BTreeMap<_, _>>()
}

#[cfg(test)]
mod tests {
    use super::extract_serde_deserialization_policy;

    #[test]
    fn source_metadata_ignores_docs_and_unrelated_attribute_tokens() {
        let item = syn::parse_quote! {
            #[doc = "#[serde(deny_unknown_fields)]"]
            #[other(deny_unknown_fields)]
            pub struct Ordinary {
                #[doc = "serde(alias = old)"]
                pub value: String,
            }
        };
        assert!(extract_serde_deserialization_policy(&item).is_empty());
    }

    #[test]
    fn source_metadata_tracks_nested_cfg_and_unsupported_input_keys() {
        let item = syn::parse_quote! {
            #[cfg_attr(feature = "serde", serde(deny_unknown_fields))]
            pub struct Strict {
                #[cfg_attr(feature = "serde", serde(alias = "old_value"))]
                pub value: String,
                #[serde(skip_deserializing)]
                pub cache: String,
            }
        };
        let policy = extract_serde_deserialization_policy(&item);
        assert!(policy.deny_unknown_fields);
        let metadata = serde_json::to_value(&policy).unwrap();
        assert_eq!(metadata["field_aliases"]["value"], serde_json::json!(["old_value"]));
        assert_eq!(policy.unsupported_field_attributes, ["skip_deserializing"]);
    }

    #[test]
    fn should_record_only_standard_is_empty_predicates() {
        let item: syn::ItemStruct = syn::parse_quote! {
            struct Policy {
                #[serde(skip_serializing_if = "Vec::is_empty")]
                tags: Vec<String>,
                #[serde(default, skip_serializing_if = "std::collections::HashMap::is_empty")]
                weights: HashMap<String, u32>,
                #[serde(default = "schemes", skip_serializing_if = "is_default_schemes")]
                schemes: Vec<String>,
                #[serde(skip_serializing_if = "helpers::is_empty")]
                custom: String,
                plain: String,
            }
        };

        let policy = extract_serde_deserialization_policy(&item);

        assert_eq!(
            policy.skipped_when_empty.into_iter().collect::<Vec<_>>(),
            ["tags", "weights"]
        );
    }
}
