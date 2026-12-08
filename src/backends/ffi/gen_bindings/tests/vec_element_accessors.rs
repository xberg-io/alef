//! Indexed element accessors for `Vec`-shaped fields: `Arc` unwrapping and set suppression.

use super::super::FfiBackend;
use super::common::{sample_api, sample_config};
use crate::core::backend::Backend;
use crate::core::ir::{CoreWrapper, EnumDef, FieldDef, TypeDef, TypeRef};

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

/// A set-typed field resolves to `TypeRef::Vec` for its JSON shape, but a `HashSet` has no
/// positional `get(index)`. The index element accessor must be suppressed; the whole-collection
/// JSON getter stays.
#[test]
fn set_named_field_does_not_get_index_element_accessor() {
    let mut api = sample_api();
    api.types.push(TypeDef {
        name: "PiiCategory".into(),
        rust_path: "my_lib::PiiCategory".into(),
        is_clone: true,
        has_serde: true,
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "RedactionConfig".into(),
        rust_path: "my_lib::RedactionConfig".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "categories".into(),
            ty: TypeRef::Vec(Box::new(TypeRef::Named("PiiCategory".into()))),
            is_set: true,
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
        !source.contains("my_lib_redaction_config_categories_get(handle: AlefHandle, index: usize)"),
        "a `HashSet` field has no positional `get(index)` and must not get an element accessor:\n{source}"
    );
    assert!(
        source.contains("fn my_lib_redaction_config_categories(handle: AlefHandle)"),
        "the whole-collection JSON getter must remain for a set field:\n{source}"
    );
}

/// An enum element crosses the C ABI as an `int32_t` discriminant and has no `_free` function, so
/// an element-handle accessor would leak a registry entry per read and its doc comment would name
/// a symbol the backend never emits. `Vec<Struct>` must keep its accessor: the struct does have a
/// `_free` and its elements are genuinely opaque handles.
#[test]
fn enum_element_field_does_not_get_index_element_accessor_but_struct_element_does() {
    let mut api = sample_api();
    api.enums.push(EnumDef {
        name: "HostMatcher".into(),
        rust_path: "my_lib::HostMatcher".into(),
        has_serde: true,
        is_copy: false,
        ..Default::default()
    });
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
        name: "SsrfPolicy".into(),
        rust_path: "my_lib::SsrfPolicy".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![
            FieldDef {
                name: "allowlist".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("HostMatcher".into()))),
                ..Default::default()
            },
            FieldDef {
                name: "tables".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("Table".into()))),
                ..Default::default()
            },
        ],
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
        !source.contains("my_lib_ssrf_policy_allowlist_get(handle: AlefHandle, index: usize)"),
        "a `Vec<Enum>` field must not get an element-handle accessor: its element is an int32_t \
         and no host matcher free function exists:\n{source}"
    );
    assert!(
        source.contains("fn my_lib_ssrf_policy_allowlist(handle: AlefHandle)"),
        "the whole-collection JSON getter must remain for a `Vec<Enum>` field:\n{source}"
    );
    assert!(
        source.contains("fn my_lib_ssrf_policy_tables_get(handle: AlefHandle, index: usize) -> AlefHandle"),
        "a `Vec<Struct>` field must keep its indexed element accessor:\n{source}"
    );
}

/// A `Vec<Bytes>` field and an `Option<Vec<Named>>` field get `_len`/`_get` companions so a host
/// can walk them without parsing the whole-array JSON. Issue #1045.
#[test]
fn bytes_and_optional_named_vecs_get_index_accessors() {
    let mut api = sample_api();
    api.types.push(TypeDef {
        name: "Image".into(),
        rust_path: "my_lib::Image".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![FieldDef {
            name: "data".into(),
            ty: TypeRef::Bytes,
            ..Default::default()
        }],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "Page".into(),
        rust_path: "my_lib::Page".into(),
        is_clone: true,
        has_serde: true,
        fields: vec![
            FieldDef {
                name: "thumbs".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Bytes)),
                ..Default::default()
            },
            FieldDef {
                name: "images".into(),
                ty: TypeRef::Vec(Box::new(TypeRef::Named("Image".into()))),
                optional: true,
                ..Default::default()
            },
        ],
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
        source.contains("fn my_lib_page_thumbs_len(handle: AlefHandle) -> usize")
            && source.contains("fn my_lib_page_thumbs_get("),
        "a Vec<Bytes> field needs _len/_get companions:\n{source}"
    );
    assert!(
        source.contains("fn my_lib_page_images_len(handle: AlefHandle) -> usize")
            && source.contains("fn my_lib_page_images_get(handle: AlefHandle, index: usize) -> AlefHandle"),
        "an Option<Vec<Named>> field needs _len/_get companions:\n{source}"
    );
    assert!(
        source.contains("obj.images.as_ref().and_then(|items| items.get(index)).cloned()"),
        "an optional Vec<Named> accessor must tolerate None:\n{source}"
    );
}
