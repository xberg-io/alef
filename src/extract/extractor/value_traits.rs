//! Records which source types implement the comparison traits and `serde::Serialize`.

use super::helpers::{
    build_rust_path, extract_binding_exclusion_reason, extract_cfg_condition, has_derive, is_pub, is_test_gated,
};
use crate::core::ir::{ApiSurface, ValueTrait};

fn value_trait(name: &str) -> Option<ValueTrait> {
    match name {
        "PartialEq" => Some(ValueTrait::PartialEq),
        "PartialOrd" => Some(ValueTrait::PartialOrd),
        "Hash" => Some(ValueTrait::Hash),
        "Serialize" => Some(ValueTrait::Serialize),
        _ => None,
    }
}

/// The traits of the unconditional `#[derive(..)]` attributes. A `cfg_attr` derive is left out: the
/// binding cannot call a comparison the build may not have. `Serialize` counts either way, as
/// `has_serde` does. ~keep
pub(super) fn derived(attrs: &[syn::Attribute]) -> Vec<ValueTrait> {
    let mut traits: Vec<ValueTrait> = attrs
        .iter()
        .filter(|attr| attr.path().is_ident("derive"))
        .filter_map(|attr| {
            attr.parse_args_with(syn::punctuated::Punctuated::<syn::Path, syn::token::Comma>::parse_terminated)
                .ok()
        })
        .flat_map(IntoIterator::into_iter)
        .filter_map(|path| value_trait(&path.segments.last()?.ident.to_string()))
        .collect();
    if has_derive(attrs, "Serialize") && !traits.contains(&ValueTrait::Serialize) {
        traits.push(ValueTrait::Serialize);
    }
    traits
}

/// The traits a `#[cfg_attr(predicate, derive(..))]` adds, each with its predicate.
pub(super) fn derived_when(attrs: &[syn::Attribute]) -> Vec<(ValueTrait, String)> {
    let mut found = Vec::new();
    for attr in attrs.iter().filter(|attr| attr.path().is_ident("cfg_attr")) {
        let Ok(parts) =
            attr.parse_args_with(syn::punctuated::Punctuated::<syn::Meta, syn::token::Comma>::parse_terminated)
        else {
            continue;
        };
        let mut parts = parts.into_iter();
        let Some(predicate) = parts.next() else {
            continue;
        };
        let predicate = quote::ToTokens::to_token_stream(&predicate).to_string();
        for list in parts.filter_map(|meta| match meta {
            syn::Meta::List(list) if list.path.is_ident("derive") => Some(list),
            _ => None,
        }) {
            let derived = derived(&[syn::parse_quote!(#[#list])]);
            found.extend(derived.into_iter().map(|implemented| (implemented, predicate.clone())));
        }
    }
    found
}

/// The type and trait of an `impl Trait for Type` comparing a type with itself. A `#[cfg]` on it is
/// the caller's to honor.
pub(super) fn implemented(item: &syn::ItemImpl) -> Option<(String, ValueTrait)> {
    let conditional = item.attrs.iter().any(|attr| attr.path().is_ident("cfg_attr"));
    if conditional || extract_binding_exclusion_reason(&item.attrs).is_some() || !item.generics.params.is_empty() {
        return None;
    }
    let (trait_path, _) = item.trait_.as_ref()?;
    let trait_segment = trait_path.segments.last()?;
    // `PartialEq<OtherType>` says nothing about comparing two values of this type. ~keep
    if !trait_segment.arguments.is_none() {
        return None;
    }
    let syn::Type::Path(self_ty) = &*item.self_ty else {
        return None;
    };
    let owner = self_ty.path.segments.last()?;
    Some((owner.ident.to_string(), value_trait(&trait_segment.ident.to_string())?))
}

pub(super) fn record(items: &[syn::Item], crate_name: &str, module_path: &str, surface: &mut ApiSurface) {
    let mut add = |name: &str, traits: Vec<ValueTrait>| {
        if !traits.is_empty() {
            let path = build_rust_path(crate_name, module_path, name);
            surface.docs_only.value_traits.entry(path).or_default().extend(traits);
        }
    };
    // A private type may share its name with a public one elsewhere, which an impl recorded by name
    // could then be attributed to. ~keep
    let private: Vec<String> = items
        .iter()
        .filter_map(|item| match item {
            syn::Item::Struct(item) if !is_pub(&item.vis) => Some(item.ident.to_string()),
            syn::Item::Enum(item) if !is_pub(&item.vis) => Some(item.ident.to_string()),
            _ => None,
        })
        .collect();
    for item in items {
        match item {
            syn::Item::Struct(item) if is_pub(&item.vis) && !is_test_gated(&item.attrs) => {
                add(&item.ident.to_string(), derived(&item.attrs));
            }
            syn::Item::Enum(item) if is_pub(&item.vis) && !is_test_gated(&item.attrs) => {
                add(&item.ident.to_string(), derived(&item.attrs));
            }
            syn::Item::Impl(item) if !is_test_gated(&item.attrs) && extract_cfg_condition(&item.attrs).is_none() => {
                if let Some((name, implemented_trait)) = implemented(item)
                    && !private.contains(&name)
                {
                    add(&name, vec![implemented_trait]);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn recorded(source: &str) -> Vec<(String, Vec<ValueTrait>)> {
        let mut surface = ApiSurface::default();
        record(&syn::parse_file(source).unwrap().items, "lib", "", &mut surface);
        surface
            .docs_only
            .value_traits
            .into_iter()
            .map(|(path, traits)| (path, traits.into_iter().collect()))
            .collect()
    }

    #[test]
    fn records_derives_and_hand_written_impls() {
        let source = "#[derive(PartialEq, Eq, std::hash::Hash)] pub struct A; \
                      pub struct B; impl PartialEq for B {} impl std::cmp::PartialOrd for B {}";

        assert_eq!(
            recorded(source),
            [
                ("lib::A".to_string(), vec![ValueTrait::PartialEq, ValueTrait::Hash]),
                (
                    "lib::B".to_string(),
                    vec![ValueTrait::PartialEq, ValueTrait::PartialOrd]
                ),
            ]
        );
    }

    #[test]
    fn records_serialize_however_it_is_implemented() {
        let source = "#[cfg_attr(feature = \"serde\", derive(serde::Serialize))] pub struct A; \
                      #[derive(Serialize)] pub struct B; pub struct C; impl serde::Serialize for C {} \
                      #[derive(serde::Deserialize)] pub struct D;";

        let serialize = |name: &str| (format!("lib::{name}"), vec![ValueTrait::Serialize]);
        assert_eq!(recorded(source), [serialize("A"), serialize("B"), serialize("C")]);
    }

    #[test]
    fn ignores_impls_a_build_may_lack_or_that_compare_other_types() {
        let source = "#[cfg_attr(feature = \"eq\", derive(PartialEq))] pub struct A; \
                      #[derive(PartialEq)] struct D; impl PartialOrd for D {} \
                      pub struct B; #[cfg(feature = \"eq\")] impl PartialEq for B {} \
                      impl PartialEq<str> for B {} \
                      pub struct C<T>(T); impl<T> PartialEq for C<T> {}";

        assert_eq!(recorded(source), []);
    }
}
