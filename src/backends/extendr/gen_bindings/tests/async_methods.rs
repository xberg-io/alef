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

fn api_with_method(configure: impl FnOnce(&mut MethodDef)) -> ApiSurface {
    let mut api = api_with_async_method(false);
    configure(&mut api.types[0].methods[0]);
    api
}

fn ref_mut_method_body(error_type: Option<&str>) -> String {
    let typ = api_with_async_method(false).types.remove(0);
    let method = MethodDef {
        name: "refresh".to_string(),
        return_type: TypeRef::Unit,
        is_async: true,
        receiver: Some(ReceiverKind::RefMut),
        error_type: error_type.map(str::to_string),
        ..Default::default()
    };
    let cfg = ExtendrBackend::binding_config("test_lib", &[]);
    crate::codegen::generators::gen_method(
        &method,
        &ExtendrBackend,
        &cfg,
        &typ,
        false,
        &ahash::AHashSet::new(),
        &ahash::AHashSet::new(),
        &ahash::AHashMap::new(),
    )
}

#[test]
fn async_ref_mut_method_moves_the_receiver_through_the_block_and_returns_it() {
    let out = ref_mut_method_body(None);
    assert!(
        out.contains("let (core_self, _) = alef_r_block_on(move || async move {"),
        "{out}"
    );
    assert!(out.contains("core_self.refresh().await"), "{out}");
    assert!(!out.contains("core_self.refresh();"), "{out}");
    assert!(!out.contains("let mut core_self = test_lib"), "{out}");
}

#[test]
fn fallible_async_ref_mut_method_awaits_before_applying_question_mark() {
    let out = ref_mut_method_body(Some("ClientError"));
    assert!(out.contains("core_self.refresh().await"), "{out}");
    assert!(out.contains("extendr_api::Error::Other"), "{out}");
    assert!(!out.contains("core_self.refresh()?"), "{out}");
}

#[test]
fn async_cow_return_is_owned_inside_the_async_block() {
    let out = generated_for(api_with_method(|m| m.returns_cow = true));
    assert!(
        out.contains("async move { core_self.fetch().await.into_owned() })"),
        "the borrowed output must be owned before it leaves the block: {out}"
    );
}

#[test]
fn fallible_async_cow_return_is_owned_inside_the_async_block() {
    let out = generated_for(api_with_method(|m| {
        m.returns_cow = true;
        m.error_type = Some("ClientError".to_string());
    }));
    assert!(out.contains("core_self.fetch().await.map(|v| v.into_owned())"), "{out}");
}
