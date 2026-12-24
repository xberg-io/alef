//! Methods of an opaque type that name an excluded type get no wrapper.

use crate::backends::wasm::WasmBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::{ApiSurface, MethodDef, ParamDef, ReceiverKind, TypeDef, TypeRef};

#[test]
fn opaque_methods_naming_an_excluded_type_are_dropped() {
    let config: NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["wasm"]

[[crates]]
name = "demo"
sources = ["src/lib.rs"]

[crates.wasm]
exclude_types = ["Snapshot"]
"#,
    )
    .expect("config");
    let config = config.resolve().expect("resolved config").remove(0);
    let snapshot = || TypeRef::Named("Snapshot".to_string());
    let method = |name: &str, params: Vec<ParamDef>, return_type: TypeRef, is_static: bool| MethodDef {
        name: name.to_string(),
        params,
        return_type,
        is_static,
        receiver: (!is_static).then_some(ReceiverKind::Ref),
        ..Default::default()
    };
    let taking_snapshot = ParamDef {
        name: "value".to_string(),
        ty: TypeRef::Optional(Box::new(snapshot())),
        ..Default::default()
    };
    let typ = |name: &str, methods: Vec<MethodDef>| TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        methods,
        is_opaque: true,
        ..Default::default()
    };
    let api = ApiSurface {
        crate_name: "demo".to_string(),
        types: vec![
            typ(
                "Client",
                vec![
                    method("capture", vec![], snapshot(), false),
                    method("restore", vec![taking_snapshot], TypeRef::Unit, false),
                    method("latest", vec![], TypeRef::Vec(Box::new(snapshot())), true),
                    method("status", vec![], TypeRef::String, false),
                ],
            ),
            typ("Snapshot", vec![]),
        ],
        ..Default::default()
    };

    let files = WasmBackend.generate_bindings(&api, &config).expect("bindings");
    let lib = &files
        .iter()
        .find(|file| file.path.ends_with("lib.rs"))
        .expect("lib.rs")
        .content;

    assert!(lib.contains("fn status("), "{lib}");
    for name in ["fn capture(", "fn restore(", "fn latest(", "WasmSnapshot"] {
        assert!(!lib.contains(name), "`{name}` must not be emitted:\n{lib}");
    }
}
