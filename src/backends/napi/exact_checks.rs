//! The range check for struct arguments of host callbacks.
//!
//! A `u64`/`usize` argument is checked before a callback is called, because a failed conversion
//! there leaves no value to pass. A struct argument holds its integers in fields, so each binding
//! struct reachable from such a parameter gets an `AlefNapiExact` implementation.

use std::collections::{BTreeMap, BTreeSet};

use ahash::AHashSet;
use syn::visit::Visit;

use crate::backends::napi::type_map::{ALEF_NAPI_UINT64, ALEF_NAPI_USIZE};
use crate::core::config::TraitBridgeConfig;
use crate::core::ir::{ApiSurface, ParamDef, PrimitiveType, TypeRef};

/// Whether a value of `ty` can hold a `u64` or `usize` at any depth.
fn holds_wide<'a>(api: &'a ApiSurface, ty: &'a TypeRef, seen: &mut AHashSet<&'a str>) -> bool {
    match ty {
        TypeRef::Primitive(PrimitiveType::U64 | PrimitiveType::Usize) => true,
        TypeRef::Optional(inner) | TypeRef::Vec(inner) => holds_wide(api, inner, seen),
        TypeRef::Map(_, value) => holds_wide(api, value, seen),
        TypeRef::Named(name) if seen.insert(name.as_str()) => {
            let structs = api.types.iter().filter(|typ| &typ.name == name);
            let enums = api.enums.iter().filter(|item| &item.name == name);
            structs
                .flat_map(|typ| typ.fields.iter().filter(|field| !field.binding_excluded))
                .chain(enums.flat_map(|item| item.variants.iter().flat_map(|variant| variant.fields.iter())))
                .any(|field| holds_wide(api, &field.ty, seen))
        }
        _ => false,
    }
}

/// The struct name of a callback parameter that has to be checked before it is converted.
pub(crate) fn checked_struct<'a>(
    api: &ApiSurface,
    param: &'a ParamDef,
    struct_param_types: &std::collections::HashSet<String>,
    context_type: Option<&str>,
) -> Option<&'a str> {
    let TypeRef::Named(name) = &param.ty else {
        return None;
    };
    let marshalled = !param.optional && context_type != Some(name.as_str()) && struct_param_types.contains(name);
    (marshalled && holds_wide(api, &param.ty, &mut AHashSet::new())).then_some(name.as_str())
}

/// Append the `AlefNapiExact` implementations the bridges' guards call to the binding module.
pub(crate) fn append_impls(
    content: &mut String,
    api: &ApiSurface,
    bridges: &[TraitBridgeConfig],
) -> anyhow::Result<()> {
    let mut roots = BTreeSet::new();
    for bridge in bridges {
        let Some(trait_type) = crate::backends::napi::trait_bridge::active_bridge_trait(bridge, api) else {
            continue;
        };
        if crate::backends::napi::trait_bridge::is_visitor_bridge(trait_type, bridge) {
            continue;
        }
        let marshalled = crate::codegen::generators::trait_bridge::native_marshalled_struct_params(trait_type, api);
        for param in trait_type.methods.iter().flat_map(|method| &method.params) {
            if let Some(name) = checked_struct(api, param, &marshalled, bridge.context_type.as_deref()) {
                roots.insert(format!("Js{name}"));
            }
        }
    }
    if roots.is_empty() {
        return Ok(());
    }
    let impls = render_impls(content, roots)?;
    content.push('\n');
    content.push_str(&impls);
    Ok(())
}

/// The type names a field type mentions.
#[derive(Default)]
struct Mentions(Vec<String>);

impl<'ast> Visit<'ast> for Mentions {
    fn visit_path_segment(&mut self, segment: &'ast syn::PathSegment) {
        self.0.push(segment.ident.to_string());
        syn::visit::visit_path_segment(self, segment);
    }
}

fn mentions(ty: &syn::Type) -> Vec<String> {
    let mut found = Mentions::default();
    found.visit_type(ty);
    found.0
}

fn cfgs(attrs: &[syn::Attribute]) -> Vec<String> {
    attrs
        .iter()
        .filter(|attr| attr.path().is_ident("cfg"))
        .map(|attr| quote::quote!(#attr).to_string())
        .collect()
}

/// Read the generated module's structs, so that the implementations name exactly the fields the
/// binding declares, under the same `cfg`s.
fn render_impls(content: &str, roots: BTreeSet<String>) -> anyhow::Result<String> {
    let file = syn::parse_file(content)?;
    let mut structs: BTreeMap<String, Vec<&syn::ItemStruct>> = BTreeMap::new();
    for item in &file.items {
        if let syn::Item::Struct(item) = item {
            structs.entry(item.ident.to_string()).or_default().push(item);
        }
    }

    // The structs that hold a wide integer, directly or through another such struct.
    let mut holding: BTreeSet<String> = BTreeSet::new();
    let holds = |ty: &syn::Type, holding: &BTreeSet<String>| {
        mentions(ty)
            .iter()
            .any(|name| name == ALEF_NAPI_UINT64 || name == ALEF_NAPI_USIZE || holding.contains(name))
    };
    loop {
        let found: Vec<String> = structs
            .iter()
            .filter(|(name, _)| !holding.contains(*name))
            .filter(|(_, items)| {
                items.iter().any(|item| {
                    item.fields
                        .iter()
                        .any(|field| field.ident.is_some() && holds(&field.ty, &holding))
                })
            })
            .map(|(name, _)| name.clone())
            .collect();
        if found.is_empty() {
            break;
        }
        holding.extend(found);
    }

    let mut pending: Vec<String> = roots.into_iter().collect();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut rendered = Vec::new();
    while let Some(name) = pending.pop() {
        if !visited.insert(name.clone()) {
            continue;
        }
        for item in structs.get(&name).into_iter().flatten() {
            let mut fields = Vec::new();
            for field in &item.fields {
                let Some(ident) = &field.ident else { continue };
                if !holds(&field.ty, &holding) {
                    continue;
                }
                pending.extend(mentions(&field.ty).into_iter().filter(|name| holding.contains(name)));
                fields.push(crate::alef_context! { name => ident.to_string(), cfgs => cfgs(&field.attrs) });
            }
            rendered.push(crate::alef_context! { name => name.clone(), cfgs => cfgs(&item.attrs), fields => fields });
        }
    }
    Ok(crate::backends::napi::template_env::render(
        "exact_checks.rs.jinja",
        crate::alef_context! { structs => rendered },
    ))
}
