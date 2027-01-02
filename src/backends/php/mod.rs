//! PHP (ext-php-rs) binding generator backend for alef.

mod gen_bindings;
mod wrapper_tests;
pub(crate) use gen_bindings::callbacks::routed as routes_callbacks;
pub mod layout;
pub mod naming;
pub(crate) mod template_env;
pub mod trait_bridge;
mod type_map;

pub use gen_bindings::PhpBackend;
pub(crate) use gen_bindings::types::{flat_field_name, is_tagged_data_enum, is_untagged_data_enum};
pub use gen_bindings::types::{is_php_prop_scalar, php_field_can_be_constructor_param};

/// The predicate the PHP extension applies to decide which field types its constructor accepts,
/// over the enum and opaque names of `api`.
pub(crate) fn constructor_param_filter(
    api: &crate::core::ir::ApiSurface,
) -> impl Fn(&crate::core::ir::TypeRef) -> bool {
    let names = |keep: &dyn Fn(&crate::core::ir::EnumDef) -> bool| -> ahash::AHashSet<String> {
        api.enums.iter().filter(|e| keep(e)).map(|e| e.name.clone()).collect()
    };
    let enum_names = names(&|e| !is_tagged_data_enum(e) && !is_untagged_data_enum(e));
    let untagged_data_enum_names = names(&is_untagged_data_enum);
    let opaque_types: ahash::AHashSet<String> = api
        .types
        .iter()
        .filter(|t| t.is_opaque)
        .map(|t| t.name.clone())
        .collect();
    move |ty| php_field_can_be_constructor_param(ty, &enum_names, &opaque_types, &untagged_data_enum_names)
}

pub(crate) const STREAM_RESULT_TYPE: &str =
    "std::result::Result<ext_php_rs::types::Zval, ext_php_rs::exception::PhpException>";

const VISITOR_EXCLUSION_TOKEN: &str = "visitor";

/// Whether PHP's binding configuration opts out of the synthetic visitor surface.
///
/// `visitor` is an established pseudo-function name used by e2e/snippet generation: it owns a
/// trait bridge rather than one Rust `FunctionDef`. PHP codegen, docs, and README generation must
/// therefore apply it to the bridge-owned trait and handle too, or those generators disagree about
/// whether the binding exposes visitors. ~keep
pub(crate) fn visitor_surface_is_excluded(config: &crate::core::config::ResolvedCrateConfig) -> bool {
    config
        .exclude
        .functions
        .iter()
        .any(|name| name == VISITOR_EXCLUSION_TOKEN)
        || config
            .php
            .as_ref()
            .is_some_and(|php| php.exclude_functions.iter().any(|name| name == VISITOR_EXCLUSION_TOKEN))
}

/// Trait/type-alias names owned by visitor bridges and hidden by PHP's `visitor` opt-out. ~keep
pub(crate) fn excluded_visitor_type_names(
    config: &crate::core::config::ResolvedCrateConfig,
) -> std::collections::HashSet<&str> {
    if !visitor_surface_is_excluded(config) {
        return std::collections::HashSet::new();
    }

    config
        .trait_bridges
        .iter()
        .filter(|bridge| bridge.param_name.as_deref() == Some(VISITOR_EXCLUSION_TOKEN))
        .flat_map(|bridge| [Some(bridge.trait_name.as_str()), bridge.type_alias.as_deref()])
        .flatten()
        .collect()
}

/// The surface PHP can bind, or `None` when that is all of `api`.
///
/// Drops the types of an opted-out visitor, and every method taking a trait object: a PHP value is
/// request-bound and cannot sit behind the `Send + Sync` trait the core method keeps.
pub(crate) fn bindable_api(
    api: &crate::core::ir::ApiSurface,
    config: &crate::core::config::ResolvedCrateConfig,
) -> Option<crate::core::ir::ApiSurface> {
    let excluded = excluded_visitor_type_names(config);
    let traits: std::collections::HashSet<&str> = api
        .types
        .iter()
        .filter(|item| item.is_trait)
        .map(|item| item.name.as_str())
        .collect();
    let takes_trait = |method: &crate::core::ir::MethodDef| {
        method
            .params
            .iter()
            .any(|param| traits.iter().any(|name| param.ty.references_named(name)))
    };
    let drops_method = api
        .types
        .iter()
        .any(|item| !item.is_trait && item.methods.iter().any(takes_trait));
    if excluded.is_empty() && !drops_method {
        return None;
    }

    let mut filtered = api.clone();
    filtered.types.retain(|item| !excluded.contains(item.name.as_str()));
    for item in filtered.types.iter_mut().filter(|item| !item.is_trait) {
        item.methods.retain(|method| {
            let drop = takes_trait(method);
            if drop {
                tracing::warn!(
                    r#type = %item.name,
                    method = %method.name,
                    "PHP cannot pass a trait object to a method; omitting it"
                );
            }
            !drop
        });
    }
    Some(filtered)
}
