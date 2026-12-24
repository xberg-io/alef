use super::*;

#[test]
fn trait_bridge_emits_all_three_fns_when_fully_configured() {
    let trait_type = make_trait_type("OcrBackend", vec![make_method("process")]);
    let bridge_cfg = make_bridge_cfg_full(
        "OcrBackend",
        "register_ocr_backend",
        Some("unregister_ocr_backend"),
        Some("clear_ocr_backends"),
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![trait_type],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_bridges(vec![bridge_cfg]);
    let files = GleamBackend.generate_bindings(&api, &config).unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("pub fn register_ocr_backend(pid: Dynamic, plugin_name: String) -> Nil"),
        "missing register fn: {content}"
    );
    assert!(
        content.contains("pub fn unregister_ocr_backend(name: String) -> Result(Nil, String)"),
        "missing unregister fn: {content}"
    );
    assert!(
        content.contains("pub fn clear_ocr_backends() -> Result(Nil, String)"),
        "missing clear fn: {content}"
    );
}

#[test]
fn non_trait_type_with_methods_emits_opaque_resource_only_once() {
    let mut client = make_type("DefaultClient", vec![]);
    client.methods = vec![make_method("chat")];

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![client],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config_with_nif("Elixir.Demo.Native");
    let files = GleamBackend.generate_bindings(&api, &config).unwrap();
    let content = &files[0].content;

    let normal_defs = content.matches("pub type DefaultClient").count();
    let opaque_defs = content.matches("pub opaque type DefaultClient").count();
    assert_eq!(opaque_defs, 1, "expected exactly one opaque emission: {content}");
    assert_eq!(
        normal_defs, 0,
        "non-trait type with methods must not be emitted as a regular type: {content}"
    );
}
