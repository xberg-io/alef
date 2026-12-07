//! Indexed element accessors for `Vec`-shaped fields: `Arc` unwrapping and set suppression.

use super::super::FfiBackend;
use super::common::{sample_api, sample_config};
use crate::core::backend::Backend;
use crate::core::ir::{CoreWrapper, FieldDef, TypeDef, TypeRef};

/// A `Vec<Arc<Named>>` field yields `Arc<Named>` from the slice's `.cloned()`, but the element
/// handle stores an owned `Named`. The generated accessor must unwrap the `Arc` before
/// `insert_handle::<Named>`; passing the `Arc` itself does not type-check.
#[test]
fn vec_arc_named_field_unwraps_arc_in_element_accessor() {
    let mut api = sample_api();
    api.types.push(TypeDef {
        name: "Table".into(),
        rust_path: "my_lib::Table".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "id".into(),
            ty: TypeRef::String,
            ..Default::default()
        }],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "PageContent".into(),
        rust_path: "my_lib::PageContent".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "tables".into(),
            ty: TypeRef::Vec(Box::new(TypeRef::Named("Table".into()))),
            vec_inner_core_wrapper: CoreWrapper::Arc,
            ..Default::default()
        }],
        ..Default::default()
    });

    let source = FfiBackend
        .generate_bindings(&api, &sample_config())
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .unwrap()
        .content;

    assert!(
        source.contains("insert_handle::<my_lib::Table>(std::sync::Arc::unwrap_or_clone(value))"),
        "Vec<Arc<Named>> element accessor must insert an owned element:\n{source}"
    );
}
