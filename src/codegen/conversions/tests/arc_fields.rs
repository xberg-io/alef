//! `Arc`-wrapped fields: the core value cannot move through `Into` in either direction, so every
//! conversion has to deref-clone out of the `Arc` and wrap back into it.

use crate::codegen::conversions::{ConversionConfig, gen_from_binding_to_core_cfg, gen_from_core_to_binding};
use crate::codegen::generators::gen_lossy_binding_to_core_fields;
use crate::core::ir::{CoreWrapper, FieldDef, TypeDef, TypeRef};
use ahash::AHashSet;

fn item() -> TypeRef {
    TypeRef::Named("Item".into())
}

fn list(inner: TypeRef) -> TypeRef {
    TypeRef::Vec(Box::new(inner))
}

fn arc_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty,
        optional,
        core_wrapper: CoreWrapper::Arc,
        ..Default::default()
    }
}

fn vec_of_arc_field(name: &str, inner: TypeRef, optional: bool) -> FieldDef {
    FieldDef {
        name: name.into(),
        ty: list(inner),
        optional,
        vec_inner_core_wrapper: CoreWrapper::Arc,
        ..Default::default()
    }
}

fn doc(field: FieldDef) -> TypeDef {
    TypeDef {
        name: "Doc".into(),
        rust_path: "demo::Doc".into(),
        fields: vec![field],
        ..Default::default()
    }
}

fn core_to_binding(field: FieldDef) -> String {
    gen_from_core_to_binding(&doc(field), "demo", &AHashSet::new())
}

fn binding_to_core(field: FieldDef) -> String {
    let owned = ConversionConfig {
        bytes_fields_are_owned_vec: true,
        ..Default::default()
    };
    gen_from_binding_to_core_cfg(&doc(field), "demo", &owned)
}

fn lossy(field: FieldDef) -> String {
    gen_lossy_binding_to_core_fields(&doc(field), "demo", false, &AHashSet::new(), false, false, &[])
}

fn assert_contains(output: &str, expected: &str) {
    assert!(output.contains(expected), "expected `{expected}` in:\n{output}");
}

#[test]
fn core_to_binding_clones_out_of_an_optional_arc() {
    assert_contains(
        &core_to_binding(arc_field("one", item(), true)),
        "one: val.one.as_deref().cloned().map(Into::into)",
    );
    assert_contains(
        &core_to_binding(arc_field("items", list(item()), true)),
        "items: val.items.as_deref().cloned().map(|v| v.into_iter().map(Into::into).collect())",
    );
    assert_contains(
        &core_to_binding(arc_field("names", list(TypeRef::String), true)),
        "names: val.names.as_deref().cloned().map(|v| v.into_iter().collect())",
    );
}

#[test]
fn core_to_binding_keeps_borrowing_conversions_of_an_optional_arc_leaf() {
    assert_contains(
        &core_to_binding(arc_field("title", TypeRef::String, true)),
        "title: val.title.map(|v| v.to_string())",
    );
    assert_contains(
        &core_to_binding(arc_field("blob", TypeRef::Bytes, true)),
        "blob: val.blob.map(|v| v.to_vec().into())",
    );
}

#[test]
fn core_to_binding_clones_each_element_of_a_vec_of_arc_strings() {
    assert_contains(
        &core_to_binding(vec_of_arc_field("tags", TypeRef::String, false)),
        "tags: val.tags.into_iter().map(|v| (*v).clone()).collect()",
    );
    assert_contains(
        &core_to_binding(vec_of_arc_field("tags", TypeRef::String, true)),
        "tags: val.tags.map(|v| v.into_iter().map(|v| (*v).clone()).collect())",
    );
}

#[test]
fn binding_to_core_routes_arc_bytes_through_vec() {
    assert_contains(
        &binding_to_core(arc_field("blob", TypeRef::Bytes, false)),
        "std::sync::Arc::new(Vec::<u8>::from(val.blob).into())",
    );
    assert_contains(
        &binding_to_core(arc_field("blob", TypeRef::Bytes, true)),
        "val.blob.map(|v| Vec::<u8>::from(v).into()).map(std::sync::Arc::new)",
    );
}

#[test]
fn binding_to_core_wraps_each_element_of_a_vec_of_arc_strings() {
    assert_contains(
        &binding_to_core(vec_of_arc_field("tags", TypeRef::String, false)),
        "val.tags.into_iter().map(std::sync::Arc::new).collect()",
    );
}

#[test]
fn delegated_method_self_literal_wraps_arc_fields() {
    let cases = [
        (
            arc_field("one", item(), false),
            "one: std::sync::Arc::new(self.one.clone().into()),",
        ),
        (
            arc_field("one", item(), true),
            "one: self.one.clone().map(Into::into).map(std::sync::Arc::new),",
        ),
        (
            arc_field("title", TypeRef::String, false),
            "title: std::sync::Arc::new(self.title.clone()),",
        ),
        (
            arc_field("items", list(item()), false),
            "items: std::sync::Arc::new(self.items.clone().into_iter().map(Into::into).collect()),",
        ),
        (
            arc_field("blob", TypeRef::Bytes, false),
            "blob: std::sync::Arc::new(Vec::<u8>::from(self.blob.clone()).into()),",
        ),
        (
            arc_field("blob", TypeRef::Bytes, true),
            "blob: self.blob.clone().map(|v| Vec::<u8>::from(v).into()).map(std::sync::Arc::new),",
        ),
        (
            vec_of_arc_field("many", item(), false),
            "many: self.many.clone().into_iter().map(|v| std::sync::Arc::new(v.into())).collect(),",
        ),
        (
            vec_of_arc_field("many", item(), true),
            "many: self.many.clone().map(|v| v.into_iter().map(|v| std::sync::Arc::new(v.into())).collect()),",
        ),
        (
            vec_of_arc_field("tags", TypeRef::String, false),
            "tags: self.tags.clone().into_iter().map(std::sync::Arc::new).collect(),",
        ),
    ];
    for (field, expected) in cases {
        assert_contains(&lossy(field), expected);
    }
}

#[test]
fn delegated_method_self_literal_maps_an_optional_bytes_field() {
    let field = FieldDef {
        name: "blob".into(),
        ty: TypeRef::Bytes,
        optional: true,
        core_wrapper: CoreWrapper::Bytes,
        ..Default::default()
    };
    assert_contains(&lossy(field), "blob: self.blob.clone().map(Into::into),");
}
