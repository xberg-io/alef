//! ext-php-rs 0.17 removed the `FromZval` impl for `&T` that 0.16 generated from
//! `#[php_class]`; it decodes `#[php_class]` values through `ClassRef<T>` instead, which derefs
//! to `T`. Every generated Vec decode site must therefore name `ClassRef<T>` explicitly rather
//! than `<&T as FromZval>`, or a consumer's generated extension fails with `E0277: &T cannot be
//! extracted from a PHP value`. These tests pin the required, optional, and nested `Vec<Named>`
//! constructor paths, each paired with a negative control on the removed `&T` form.

use super::*;
use crate::backends::php::type_map::PhpMapper;

fn field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.to_string(),
        ty,
        optional,
        ..Default::default()
    }
}

fn mapper() -> PhpMapper {
    PhpMapper {
        enum_names: AHashSet::new(),
        data_enum_names: AHashSet::new(),
        untagged_data_enum_names: AHashSet::new(),
        json_string_enum_names: AHashSet::new(),
        debug_enum_names: Default::default(),
        checked_return_names: Default::default(),
    }
}

fn struct_methods(typ: &TypeDef) -> String {
    gen_struct_methods_with_exclude(
        typ,
        &mapper(),
        true,
        "test_lib",
        &AHashSet::new(),
        &AHashSet::new(),
        &[],
        &[],
        &AHashSet::new(),
        &[],
        &AHashSet::new(),
        &[],
    )
    .expect("struct methods generate")
}

#[test]
fn required_vec_of_plain_struct_decodes_through_class_ref() {
    let typ = TypeDef {
        name: "Attributes".to_string(),
        rust_path: "test_lib::Attributes".to_string(),
        fields: vec![field(
            "key_values",
            TypeRef::Vec(Box::new(TypeRef::Named("KeyValueAttribute".to_string()))),
            false,
        )],
        has_serde: true,
        ..Default::default()
    };

    let out = struct_methods(&typ);

    assert!(
        out.contains("from_zval(item)"),
        "the Vec decode must be emitted at all, got:\n{out}"
    );
    assert!(
        out.contains("<ext_php_rs::types::ClassRef<KeyValueAttribute> as ext_php_rs::convert::FromZval>::from_zval"),
        "a `#[php_class]` Vec element must decode through ClassRef<T> under ext-php-rs 0.17, got:\n{out}"
    );
    assert!(
        !out.contains("<&KeyValueAttribute as ext_php_rs::convert::FromZval>"),
        "0.17 no longer implements FromZval for &T; the removed form must not be emitted, got:\n{out}"
    );
}

#[test]
fn optional_vec_of_plain_struct_decodes_through_class_ref() {
    let typ = TypeDef {
        name: "ChunkClassificationConfig".to_string(),
        rust_path: "test_lib::ChunkClassificationConfig".to_string(),
        fields: vec![
            field("prompt_template", TypeRef::String, false),
            field(
                "definitions",
                TypeRef::Vec(Box::new(TypeRef::Named("Definition".to_string()))),
                true,
            ),
        ],
        has_serde: true,
        ..Default::default()
    };

    let out = struct_methods(&typ);

    assert!(
        out.contains("if let Some(ht) = definitions"),
        "the optional Vec branch must be emitted, got:\n{out}"
    );
    assert!(
        out.contains("<ext_php_rs::types::ClassRef<Definition> as ext_php_rs::convert::FromZval>::from_zval"),
        "the optional Vec decode must go through ClassRef<T> too, got:\n{out}"
    );
    assert!(
        !out.contains("<&Definition as ext_php_rs::convert::FromZval>"),
        "the removed `&T` decode form must not survive on the optional path, got:\n{out}"
    );
}

#[test]
fn nested_vec_of_plain_struct_decodes_through_class_ref() {
    let typ = TypeDef {
        name: "Annotation".to_string(),
        rust_path: "test_lib::Annotation".to_string(),
        fields: vec![
            field("kind", TypeRef::String, false),
            field(
                "ink_list",
                TypeRef::Vec(Box::new(TypeRef::Vec(Box::new(TypeRef::Named("Point".to_string()))))),
                true,
            ),
        ],
        has_serde: true,
        ..Default::default()
    };

    let out = struct_methods(&typ);

    assert!(
        out.contains("let Some(row_ht) = row.array()"),
        "the nested Vec row decode must be emitted, got:\n{out}"
    );
    assert!(
        out.contains("<ext_php_rs::types::ClassRef<Point> as ext_php_rs::convert::FromZval>::from_zval"),
        "a nested Vec element must decode through ClassRef<T> too, got:\n{out}"
    );
    assert!(
        !out.contains("<&Point as ext_php_rs::convert::FromZval>"),
        "the removed `&T` decode form must not survive on the nested path, got:\n{out}"
    );
}
