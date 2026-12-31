use crate::core::ir::EnumVariant;

use super::attributes::{
    extract_binding_exclusion_reason, extract_cfg_condition, extract_serde_rename_all, extract_version_annotation,
    for_each_serde_meta_list, has_alef_sensitive, has_serde_untagged,
};
use super::fields::extract_field;
use super::rustdoc::extract_doc_comments;

/// Extract an enum variant with its fields.
pub(crate) fn extract_enum_variant(v: &syn::Variant) -> EnumVariant {
    let is_tuple = matches!(&v.fields, syn::Fields::Unnamed(_));
    // The serde-default half of `extract_field`'s return is discarded here: a variant's fields
    // never go through `#[derive(Default)]`/manual `impl Default` folding, so there is nothing
    // for `postprocess::warn_on_default_disagreement` to compare it against. ~keep
    // A variant's own `rename_all` cases its field names and overrides the enum's
    // `rename_all_fields`, so it is recorded as each field's rename. ~keep
    let field_rule = extract_serde_rename_all(&v.attrs);
    let variant_fields = match &v.fields {
        syn::Fields::Named(named) => named
            .named
            .iter()
            .map(|f| {
                let (mut field, _) = extract_field(f, None);
                if field.serde_rename.is_none() && field_rule.is_some() {
                    let wire = crate::codegen::naming::wire_field_name(&field.name, None, field_rule.as_deref());
                    field.serde_rename = Some(wire);
                }
                field
            })
            .collect(),
        syn::Fields::Unnamed(unnamed) => unnamed
            .unnamed
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let (mut field, _) = extract_field(f, None);
                field.name = format!("_{i}");
                field
            })
            .collect(),
        syn::Fields::Unit => vec![],
    };
    let serde_rename = extract_variant_rename(&v.attrs);

    let binding_exclusion_reason = extract_binding_exclusion_reason(&v.attrs);
    let binding_excluded = binding_exclusion_reason.is_some();
    let cfg = extract_cfg_condition(&v.attrs);
    let serde_untagged = has_serde_untagged(&v.attrs);

    EnumVariant {
        is_non_exhaustive: v.attrs.iter().any(|a| a.path().is_ident("non_exhaustive")),
        name: v.ident.to_string(),
        fields: variant_fields,
        doc: extract_doc_comments(&v.attrs),
        is_default: v.attrs.iter().any(|a| a.path().is_ident("default")),
        serde_rename,
        is_tuple,
        sensitive: has_alef_sensitive(&v.attrs),
        binding_excluded,
        binding_exclusion_reason,
        originally_had_data_fields: false,
        cfg,
        serde_untagged,
        version: extract_version_annotation(&v.attrs),
    }
}

/// The `rename` of a variant: `rename = "x"`, or the serialized name of
/// `rename(serialize = "x", ...)`. `rename_all` is a different attribute.
fn extract_variant_rename(attrs: &[syn::Attribute]) -> Option<String> {
    let mut found = None;
    for_each_serde_meta_list(attrs, |list| {
        let Ok(entries) = list.parse_args_with(MetaList::parse_terminated) else {
            return;
        };
        for entry in entries.iter().filter(|entry| entry.path().is_ident("rename")) {
            let name =
                match entry {
                    syn::Meta::NameValue(pair) => literal(pair),
                    syn::Meta::List(directions) => directions
                        .parse_args_with(MetaList::parse_terminated)
                        .ok()
                        .and_then(|directions| {
                            directions.iter().find_map(|direction| match direction {
                                syn::Meta::NameValue(pair) => literal(pair),
                                _ => None,
                            })
                        }),
                    syn::Meta::Path(_) => None,
                };
            found = found.take().or(name);
        }
    });
    found
}

type MetaList = syn::punctuated::Punctuated<syn::Meta, syn::Token![,]>;

fn literal(pair: &syn::MetaNameValue) -> Option<String> {
    match &pair.value {
        syn::Expr::Lit(syn::ExprLit {
            lit: syn::Lit::Str(value),
            ..
        }) => Some(value.value()),
        _ => None,
    }
}
