use crate::adapters::AdapterBodies;
use crate::backends::php::gen_bindings::functions::{
    gen_async_instance_method, gen_instance_method, gen_static_method,
};
use crate::backends::php::type_map::PhpMapper;
use crate::core::config::{AdapterConfig, AdapterPattern, Language, ResolvedCrateConfig};
use crate::core::ir::{MethodDef, ReceiverKind, TypeDef, TypeRef};
use ahash::{AHashMap, AHashSet};

const TYPE_NAME: &str = "Sampler";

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
    gen_static_method(method, mapper, &opaque, &opaque_type(), &mutex, "test_lib")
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
        "pub fn sample_bytes(&self) -> PhpResult<ext_php_rs::binary::Binary<u8>>",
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
        "pub fn sample_bytes(&self) -> PhpResult<Option<ext_php_rs::binary::Binary<u8>>>",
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

fn async_bytes_adapter() -> AdapterConfig {
    AdapterConfig {
        name: "sample_bytes".to_string(),
        pattern: AdapterPattern::AsyncMethod,
        core_path: "sample_bytes".to_string(),
        params: Vec::new(),
        returns: Some("bytes::Bytes".to_string()),
        error_type: Some("SampleError".to_string()),
        owner_type: Some(TYPE_NAME.to_string()),
        item_type: None,
        gil_release: false,
        trait_name: None,
        trait_method: None,
        detect_async: false,
        request_type: None,
        skip_languages: Vec::new(),
    }
}

/// An async adapter body delegates through `WORKER_RUNTIME.block_on`, which the earlier
/// `Binary<u8>` fix did not cover: the method declared `Binary<u8>` while the body still
/// returned `Vec<u8>`. Both sides of the emitted method are checked here so the shape cannot
/// drift back apart.
#[test]
fn delegated_async_bytes_method_declares_binary_and_wraps_body() {
    let mapper = mapper();
    let opaque = AHashSet::from([TYPE_NAME.to_string()]);
    let mutex = AHashSet::new();
    let config = ResolvedCrateConfig {
        name: "sample".to_string(),
        ..ResolvedCrateConfig::default()
    };
    let body = crate::adapters::async_method::generate_body(&async_bytes_adapter(), Language::Php, &config)
        .expect("PHP async adapter body is generated");
    let adapter_bodies: AdapterBodies = AHashMap::from([(format!("{TYPE_NAME}.sample_bytes"), body)]);

    let mut method = instance_method(TypeRef::Bytes, true);
    method.error_type = Some("SampleError".to_string());
    let code = gen_async_instance_method(
        &method,
        &mapper,
        true,
        TYPE_NAME,
        &opaque,
        &mapper.enum_names,
        "test_lib",
        &adapter_bodies,
        &mutex,
    );

    assert!(
        code.contains("pub fn sample_bytes(&self) -> PhpResult<ext_php_rs::binary::Binary<u8>>"),
        "the delegated method must declare the Binary return:\n{code}"
    );
    assert!(
        code.contains("WORKER_RUNTIME.block_on"),
        "the delegated body must block on the worker runtime:\n{code}"
    );
    assert!(
        code.contains(".map(ext_php_rs::binary::Binary::new)"),
        "the delegated body must wrap the byte payload in Binary:\n{code}"
    );
    assert!(
        !code.contains("to_vec"),
        "the delegated body must not convert the payload to Vec<u8>:\n{code}"
    );
}
