use crate::backends::php::gen_bindings::functions::{
    gen_async_instance_method, gen_instance_method, gen_static_method,
};
use crate::backends::php::type_map::PhpMapper;
use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

const TYPE_NAME: &str = "Sampler";

fn mapper() -> PhpMapper {
    PhpMapper {
        enum_names: AHashSet::new(),
        data_enum_names: AHashSet::new(),
        untagged_data_enum_names: AHashSet::new(),
        json_string_enum_names: AHashSet::new(),
    }
}

fn opaque_type() -> TypeDef {
    TypeDef {
        name: TYPE_NAME.to_string(),
        rust_path: "test_lib::Sampler".to_string(),
        is_opaque: true,
        ..TypeDef::default()
    }
}

fn instance_method(return_type: TypeRef, is_async: bool) -> MethodDef {
    MethodDef {
        name: "sample_bytes".to_string(),
        return_type,
        receiver: Some(ReceiverKind::Ref),
        is_async,
        returns_ref: true,
        ..MethodDef::default()
    }
}

fn static_method(return_type: TypeRef) -> MethodDef {
    MethodDef {
        name: "sample_bytes".to_string(),
        return_type,
        is_static: true,
        returns_ref: true,
        ..MethodDef::default()
    }
}

fn render_instance(method: &MethodDef, mapper: &PhpMapper) -> String {
    let opaque = AHashSet::from([TYPE_NAME.to_string()]);
    let adapters = AHashMap::new();
    let mutex = AHashSet::new();
    if method.is_async {
        gen_async_instance_method(
            method,
            mapper,
            true,
            TYPE_NAME,
            &opaque,
            &mapper.enum_names,
            "test_lib",
            &adapters,
            &mutex,
        )
    } else {
        gen_instance_method(
            method,
            mapper,
            true,
            TYPE_NAME,
            &opaque,
            &mapper.enum_names,
            "test_lib",
            &adapters,
            &mutex,
        )
    }
}

fn render_static(method: &MethodDef, mapper: &PhpMapper) -> String {
    let opaque = AHashSet::new();
    let mutex = AHashSet::new();
    gen_static_method(method, mapper, &opaque, &opaque_type(), &mutex)
}

fn assert_binary_return(code: &str, expected_sig: &str, forbidden_sig: &str) {
    assert!(code.contains(expected_sig), "expected `{expected_sig}` in:\n{code}");
    assert!(
        !code.contains(forbidden_sig),
        "must not declare `{forbidden_sig}` in:\n{code}"
    );
    assert!(
        code.contains("ext_php_rs::binary::Binary::new"),
        "the body must wrap the payload in Binary:\n{code}"
    );
}

#[test]
fn bytes_instance_method_declares_binary_return() {
    let mapper = mapper();
    let code = render_instance(&instance_method(TypeRef::Bytes, false), &mapper);

    assert_binary_return(
        &code,
        "pub fn sample_bytes(&self) -> ext_php_rs::binary::Binary<u8>",
        "pub fn sample_bytes(&self) -> Vec<u8>",
    );
}

#[test]
fn optional_bytes_instance_method_declares_optional_binary_return() {
    let mapper = mapper();
    let code = render_instance(
        &instance_method(TypeRef::Optional(Box::new(TypeRef::Bytes)), false),
        &mapper,
    );

    assert_binary_return(
        &code,
        "pub fn sample_bytes(&self) -> Option<ext_php_rs::binary::Binary<u8>>",
        "pub fn sample_bytes(&self) -> Option<Vec<u8>>",
    );
}

#[test]
fn bytes_async_instance_method_declares_binary_return() {
    let mapper = mapper();
    let code = render_instance(&instance_method(TypeRef::Bytes, true), &mapper);

    assert_binary_return(
        &code,
        "pub fn sample_bytes(&self) -> ext_php_rs::binary::Binary<u8>",
        "pub fn sample_bytes(&self) -> Vec<u8>",
    );
}

#[test]
fn optional_bytes_async_instance_method_declares_optional_binary_return() {
    let mapper = mapper();
    let code = render_instance(
        &instance_method(TypeRef::Optional(Box::new(TypeRef::Bytes)), true),
        &mapper,
    );

    assert_binary_return(
        &code,
        "pub fn sample_bytes(&self) -> Option<ext_php_rs::binary::Binary<u8>>",
        "pub fn sample_bytes(&self) -> Option<Vec<u8>>",
    );
}

#[test]
fn bytes_static_method_declares_binary_return() {
    let mapper = mapper();
    let code = render_static(&static_method(TypeRef::Bytes), &mapper);

    assert_binary_return(
        &code,
        "pub fn sample_bytes() -> ext_php_rs::binary::Binary<u8>",
        "pub fn sample_bytes() -> Vec<u8>",
    );
}

#[test]
fn optional_bytes_static_method_declares_optional_binary_return() {
    let mapper = mapper();
    let code = render_static(&static_method(TypeRef::Optional(Box::new(TypeRef::Bytes))), &mapper);

    assert_binary_return(
        &code,
        "pub fn sample_bytes() -> Option<ext_php_rs::binary::Binary<u8>>",
        "pub fn sample_bytes() -> Option<Vec<u8>>",
    );
}
