use crate::core::ir::{ApiSurface, EntrypointDef, EntrypointKind, MethodDef, ParamDef, ServiceDef, TypeRef};

/// A service entrypoint and configurator taking a mutex-held handle, with callbacks or without.
fn locked_handle_service(trait_bridges: &str) -> String {
    let config: crate::core::config::NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"php\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n{trait_bridges}"
    ))
    .unwrap();
    let config = config.resolve().unwrap().remove(0);
    let method = |name: &str| MethodDef {
        name: name.into(),
        ..MethodDef::default()
    };
    let counter = ParamDef {
        name: "counter".into(),
        ty: TypeRef::Named("Counter".into()),
        ..ParamDef::default()
    };
    let opaque = |name: &str, methods| crate::core::ir::TypeDef {
        name: name.into(),
        rust_path: format!("sample::{name}"),
        is_opaque: true,
        methods,
        ..Default::default()
    };
    let api = ApiSurface {
        types: vec![
            opaque(
                "Counter",
                vec![MethodDef {
                    receiver: Some(crate::core::ir::ReceiverKind::RefMut),
                    ..method("add")
                }],
            ),
            crate::core::ir::TypeDef {
                name: "Backend".into(),
                rust_path: "sample::Backend".into(),
                is_trait: true,
                ..Default::default()
            },
        ],
        services: vec![ServiceDef {
            name: "Runner".into(),
            rust_path: "sample::Runner".into(),
            constructor: method("new"),
            configurators: vec![MethodDef {
                params: vec![counter.clone()],
                ..method("limit")
            }],
            registrations: Vec::new(),
            entrypoints: vec![EntrypointDef {
                method: "run".into(),
                kind: EntrypointKind::Run,
                is_async: false,
                params: vec![counter],
                return_type: TypeRef::Unit,
                error_type: None,
                doc: String::new(),
            }],
            doc: String::new(),
            cfg: None,
        }],
        ..ApiSurface::default()
    };
    let rust = super::rust::gen_service_rs(&api, &config);
    syn::parse_file(&rust).unwrap_or_else(|error| panic!("{error}: {rust}"));
    rust
}

#[test]
fn a_locked_handle_is_checked_before_a_service_locks_it_only_where_callbacks_run() {
    let routed = locked_handle_service("[[crates.trait_bridges]]\ntrait_name = \"Backend\"\n");
    let plain = locked_handle_service("");

    let checks: Vec<usize> = routed.match_indices("reject_busy").map(|(at, _)| at).collect();
    let locks: Vec<usize> = routed.match_indices(".lock()").map(|(at, _)| at).collect();
    assert_eq!((checks.len(), locks.len()), (2, 2), "{routed}");
    assert!(
        checks[0] < locks[0] && locks[0] < checks[1] && checks[1] < locks[1],
        "{routed}"
    );
    assert!(
        !plain.contains("reject_busy") && plain.matches(".lock()").count() == 2,
        "{plain}"
    );
}
