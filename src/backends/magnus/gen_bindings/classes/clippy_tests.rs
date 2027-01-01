use super::*;

fn opaque_client() -> TypeDef {
    TypeDef {
        name: "Client".to_string(),
        rust_path: "sample_core::Client".to_string(),
        is_opaque: true,
        is_clone: true,
        ..Default::default()
    }
}

#[test]
fn opaque_sync_method_releases_the_gvl_around_the_core_call() {
    let typ = opaque_client();
    let method = MethodDef {
        name: "fetch".to_string(),
        receiver: Some(ReceiverKind::Ref),
        return_type: TypeRef::Named("Response".to_string()),
        error_type: Some("Error".to_string()),
        ..Default::default()
    };
    let code = gen_opaque_instance_method(
        &typ,
        &method,
        &MagnusMapper,
        "Client",
        &AHashSet::default(),
        &AHashSet::default(),
        "sample_core",
        false,
        &AHashSet::default(),
        &Default::default(),
    );
    assert!(
        code.contains("alef_magnus_run_without_gvl(move || inner.fetch())"),
        "a sync instance method must run its core call detached: {code}"
    );
    assert!(
        code.contains(".map_err(alef_magnus_err)?;"),
        "the magnus error conversion needs the GVL and stays outside: {code}"
    );
}

#[test]
fn struct_sync_method_releases_the_gvl_around_the_core_call() {
    let typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "sample_core::Config".to_string(),
        is_clone: true,
        ..Default::default()
    };
    let method = MethodDef {
        name: "normalized".to_string(),
        receiver: Some(ReceiverKind::Ref),
        return_type: TypeRef::String,
        ..Default::default()
    };
    let code = gen_instance_method(&method, &MagnusMapper, &typ, &AHashSet::default(), "sample_core");
    assert!(
        code.contains("alef_magnus_run_without_gvl(move || core_self.normalized())"),
        "a sync struct method must run its core call detached: {code}"
    );
}

#[test]
fn borrowed_return_keeps_the_gvl() {
    let typ = TypeDef {
        name: "Config".to_string(),
        rust_path: "sample_core::Config".to_string(),
        is_clone: true,
        ..Default::default()
    };
    let method = MethodDef {
        name: "label".to_string(),
        receiver: Some(ReceiverKind::Ref),
        return_type: TypeRef::String,
        returns_ref: true,
        ..Default::default()
    };
    let code = gen_instance_method(&method, &MagnusMapper, &typ, &AHashSet::default(), "sample_core");
    assert!(
        !code.contains("alef_magnus_run_without_gvl"),
        "a borrow cannot cross the closure boundary, so the call keeps the GVL: {code}"
    );
}

#[test]
fn opaque_async_method_runs_block_on_without_the_gvl() {
    let typ = opaque_client();
    let method = MethodDef {
        name: "fetch".to_string(),
        receiver: Some(ReceiverKind::Ref),
        return_type: TypeRef::Named("Response".to_string()),
        error_type: Some("Error".to_string()),
        is_async: true,
        ..Default::default()
    };
    let code = gen_opaque_async_instance_method(
        &typ,
        &method,
        &MagnusMapper,
        "Client",
        &AHashSet::default(),
        &AHashSet::default(),
        "sample_core",
        false,
        &Default::default(),
    );
    assert!(
        code.contains("alef_magnus_block_on(move ||") && code.contains("alef_magnus_runtime().block_on("),
        "an async instance method must run block_on through the helper that detaches from the GVL: {code}"
    );
    assert!(
        code.contains("let result = result.map_err(alef_magnus_err)?;"),
        "the magnus error conversion needs the GVL and stays outside: {code}"
    );
}

#[test]
fn should_preserve_owned_core_method_name_with_targeted_borrowed_wrapper_allowance() {
    let typ = TypeDef {
        name: "Context".to_string(),
        rust_path: "sample_core::Context".to_string(),
        is_clone: true,
        ..Default::default()
    };
    for (name, expected_allowance) in [("into_owned", true), ("label", false)] {
        let method = MethodDef {
            name: name.to_string(),
            receiver: Some(ReceiverKind::Owned),
            return_type: TypeRef::String,
            ..Default::default()
        };
        let code = gen_instance_method(&method, &MagnusMapper, &typ, &AHashSet::default(), "sample_core");
        let parsed: syn::ImplItemFn = syn::parse_str(&code).expect("generated method must parse");
        assert_eq!(parsed.sig.ident, name);
        assert!(matches!(
            parsed.sig.receiver().expect("wrapper must receive self").kind,
            syn::ReceiverKind::Reference(..)
        ));
        assert_eq!(
            code.contains("clippy::wrong_self_convention"),
            expected_allowance,
            "only a consuming core into_* method needs the borrowed Ruby wrapper exception: {code}"
        );
        assert!(
            code.contains(&format!("core_self.{name}()")),
            "must call the original core API: {code}"
        );
    }
}
