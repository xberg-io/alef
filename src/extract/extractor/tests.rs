use super::reexports::{UseFilter, collect_use_names, find_crate_source, merge_surface, merge_surface_filtered};
use super::*;
use crate::core::ir::{PrimitiveType, ReceiverKind, TypeRef};
use std::path::PathBuf;

/// Helper: parse source and extract into an ApiSurface.
fn extract_from_source(source: &str) -> ApiSurface {
    // `Result` alias hints live in thread-local state, so a single-threaded test run would
    // otherwise carry one test's aliases into the next. ~keep
    type_resolver::reset_result_error_hints();
    let file = syn::parse_str::<syn::File>(source).expect("failed to parse test source");
    result_hints::collect_inline_items(&file.items).expect("collect Result aliases");
    let mut surface = ApiSurface {
        docs_only: Default::default(),
        crate_name: "test_crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
        unresolved_modules: Vec::new(),
    };
    let mut visited = VisitedSources::default();
    let mut rwa = ahash::AHashSet::new();
    let mut pending_serde_defaults = SerdeDefaultsByType::default();
    let mut private_module_paths = ahash::AHashSet::new();
    extract_items(
        &file.items,
        Path::new("test.rs"),
        true,
        "test_crate",
        "",
        &mut surface,
        None,
        &mut visited,
        &mut rwa,
        &mut pending_serde_defaults,
        &mut private_module_paths,
    )
    .unwrap();
    paths::validate_no_private_path_leaks(&surface, "test_crate", &private_module_paths).unwrap();
    resolve_public_default_functions(&mut surface);
    resolve_newtypes(&mut surface);
    resolve_enum_field_defaults(&mut surface);
    surface
}

mod cfg_test_gating;
mod defaults;
mod duplicate_items;
mod exclusions;
mod extraction_area;
mod forward_result_alias;
mod futures_returns;
mod qualified_arc;
mod reexports;
mod result_alias;
mod serde;
mod std_traits;
mod unsupported_generics;
mod versioning;

#[test]
fn private_named_fields_are_recorded_by_name() {
    let surface = extract_from_source(
        "pub struct NodeContext<'a> {\n    pub tag_name: std::borrow::Cow<'a, str>,\n    attributes: std::collections::BTreeMap<String, String>,\n    pub(crate) depth: usize,\n}\n",
    );
    let typ = surface.types.iter().find(|typ| typ.name == "NodeContext").unwrap();
    assert!(typ.has_private_fields);
    let private: Vec<(&str, &crate::core::ir::TypeRef)> = typ
        .private_fields
        .iter()
        .map(|field| (field.name.as_str(), &field.ty))
        .collect();
    assert_eq!(
        private,
        vec![
            (
                "attributes",
                &crate::core::ir::TypeRef::Map(
                    Box::new(crate::core::ir::TypeRef::String),
                    Box::new(crate::core::ir::TypeRef::String)
                )
            ),
            (
                "depth",
                &crate::core::ir::TypeRef::Primitive(crate::core::ir::PrimitiveType::Usize)
            ),
        ]
    );
    assert_eq!(typ.fields.len(), 1);
}
