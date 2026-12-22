//! Async `fn` instance methods must be driven to completion on the R runtime, as async free
//! functions already are, rather than returning or converting the bare future.

use super::*;

fn async_fetch_method() -> MethodDef {
    MethodDef {
        name: "fetch".to_string(),
        return_type: TypeRef::String,
        is_async: true,
        receiver: Some(ReceiverKind::Ref),
        ..Default::default()
    }
}

fn api_with_async_method(is_opaque: bool) -> ApiSurface {
    let mut api = make_api_surface();
    api.functions.clear();
    api.types = vec![TypeDef {
        name: "Client".to_string(),
        rust_path: "test_lib::Client".to_string(),
        fields: if is_opaque {
            vec![]
        } else {
            vec![make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false)]
        },
        methods: vec![async_fetch_method()],
        is_opaque,
        is_clone: true,
        ..Default::default()
    }];
    api
}

fn generated(is_opaque: bool) -> String {
    generated_for(api_with_async_method(is_opaque))
}

fn generated_for(api: ApiSurface) -> String {
    let files = ExtendrBackend.generate_bindings(&api, &make_config()).unwrap();
    files[0].content.clone()
}

#[test]
fn opaque_async_instance_method_is_awaited_on_the_r_runtime() {
    let out = generated(true);
    assert!(out.contains("fn fetch"), "{out}");
    assert!(out.contains("alef_r_block_on"), "{out}");
    assert!(out.contains(".fetch().await"), "{out}");
}

#[test]
fn non_opaque_async_instance_method_is_awaited_on_the_r_runtime() {
    let out = generated(false);
    assert!(out.contains("fn fetch"), "{out}");
    assert!(out.contains("alef_r_block_on"), "{out}");
    assert!(out.contains(".fetch().await"), "{out}");
}

#[test]
fn fallible_non_opaque_async_instance_method_maps_the_error_for_r() {
    let mut api = api_with_async_method(false);
    api.types[0].methods[0].error_type = Some("ClientError".to_string());
    let out = generated_for(api);
    assert!(out.contains(".fetch().await"), "{out}");
    assert!(out.contains("extendr_api::Error::Other"), "{out}");
}
