use super::*;

/// Every synchronous trait callback used to spawn a 32 MiB OS thread and build a fresh Tokio
/// runtime per call. One process-wide runtime with the 16 MiB worker stack replaces it, the same
/// way the Rustler bridge does (issue #1046).
#[test]
fn trait_callbacks_share_one_process_wide_runtime() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let lib = find_file(&files, "packages/dart/rust/src/lib.rs").expect("lib.rs not found");

    assert!(
        lib.contains("fn alef_dart_runtime() -> &'static tokio::runtime::Runtime"),
        "the generated crate must expose the shared runtime helper:\n{lib}"
    );
    assert_eq!(
        lib.matches("tokio::runtime::Builder::new_multi_thread()").count(),
        1,
        "the shared runtime must be built exactly once:\n{lib}"
    );
    assert!(
        lib.contains(".thread_stack_size(DART_RUNTIME_STACK_SIZE_BYTES)"),
        "the shared runtime must keep the widened worker stack:\n{lib}"
    );
    assert!(
        lib.contains("alef_dart_block_on(__fut)"),
        "a sync trait callback must drive the shared runtime helper:\n{lib}"
    );
    assert!(
        !lib.contains("Builder::new_current_thread()"),
        "a trait callback must not build a runtime per call:\n{lib}"
    );
    assert_eq!(
        lib.matches("std::thread::Builder::new()").count(),
        1,
        "only the shared widened wait helper may spawn a scoped thread, not each callback:\n{lib}"
    );
    assert!(
        lib.contains(".stack_size(DART_RUNTIME_STACK_SIZE_BYTES)"),
        "the scoped wait thread must reuse the widened stack constant:\n{lib}"
    );
    assert!(
        !lib.contains("VISITOR_BLOCK_ON_STACK_SIZE_BYTES"),
        "the per-call widened thread must be gone:\n{lib}"
    );
}
