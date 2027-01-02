use super::*;

#[test]
fn swift_string_param_not_wrapped() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "syn".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "do_thing".to_string(),
            rust_path: "syn::do_thing".to_string(),
            original_rust_path: String::new(),
            params: vec![make_param("mime_type", TypeRef::String)],
            return_type: TypeRef::String,
            original_return_type: None,
            doc: "".to_string(),
            error_type: Some("String".to_string()),
            is_async: true,
            cfg: None,
            sanitized: false,
            return_sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("let _rb_mimeType = RustString(mimeType)"),
        "plain String param must be converted once before async bridge call:\n{content}"
    );
    assert!(
        content.contains("RustBridge.doThing(_rb_mimeType"),
        "async call should pass converted RustString local to bridge:\n{content}"
    );
}

#[test]
fn first_class_struct_emits_instance_methods() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    fn make_field(name: &str, ty: TypeRef, optional: bool) -> FieldDef {
        FieldDef {
            version: Default::default(),
            name: name.to_string(),
            ty,
            optional,
            default: None,
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: None,
            core_wrapper: CoreWrapper::None,
            vec_inner_core_wrapper: CoreWrapper::None,
            newtype_wrapper: None,
            is_set: false,
            serde_rename: None,
            serde_flatten: false,
            serde_with: None,
            serde_skip_serializing_if: false,
            serde_skip: false,
            sensitive: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            original_type: None,
            ..Default::default()
        }
    }

    let ty = TypeDef {
        name: "Message".to_string(),
        rust_path: "demo::Message".to_string(),
        original_rust_path: String::new(),
        fields: vec![make_field("content", TypeRef::String, false)],
        methods: vec![MethodDef {
            name: "text".to_string(),
            params: vec![],
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
            doc: "Get message text".to_string(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            version: Default::default(),
        }],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: true,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let cfg = make_config();
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![ty],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = SwiftBackend;
    let files = backend.generate_bindings(&api, &cfg).expect("generation must succeed");

    println!("Generated {} files:", files.len());
    for f in &files {
        println!("  - {}", f.path.display());
    }

    let bindings_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .expect("must have swift file");
    let content = &bindings_file.content;

    println!("Generated Swift content:\n{}", content);

    assert!(
        content.contains("public func text()"),
        "missing text() method in:\n{}",
        content
    );
    assert!(
        content.contains("-> String?"),
        "missing return type -> String? in:\n{}",
        content
    );
}

#[test]
fn opaque_type_returned_from_free_function_emits_forwarder() {
    use alef::core::ir::ErrorVariant;

    fn make_function(name: &str, return_type: TypeRef) -> FunctionDef {
        FunctionDef {
            name: name.to_string(),
            rust_path: format!("demo::{name}"),
            params: vec![make_param("name", TypeRef::String)],
            return_type,
            original_return_type: None,
            is_async: false,
            doc: String::new(),
            error_type: Some("Error".to_string()),
            binding_excluded: false,
            binding_exclusion_reason: None,
            cfg: None,
            sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            original_rust_path: String::new(),
            return_sanitized: false,
            version: Default::default(),
        }
    }

    let language_type = TypeDef {
        name: "Language".to_string(),
        rust_path: "demo::Language".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
        is_opaque: true,
        is_clone: true,
        is_copy: false,
        doc: String::new(),
        cfg: None,
        is_trait: false,
        has_default: false,
        has_stripped_cfg_fields: false,
        is_return_type: false,
        serde_rename_all: None,
        has_serde: false,
        serde_container_default: false,
        serde_deserialization: Default::default(),
        serde_container_conversion: Default::default(),
        super_traits: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let mut cfg = make_config();
    cfg.opaque_types
        .insert("Language".to_string(), "external_runtime::Language".to_string());

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![language_type],
        functions: vec![make_function("get_language", TypeRef::Named("Language".to_string()))],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "Error".to_string(),
            rust_path: "demo::Error".to_string(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "Unknown".to_string(),
                error_code: None,
                message_template: Some("Unknown error".to_string()),
                is_unit: true,
                fields: vec![],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_tuple: false,
                doc: String::new(),
            }],
            doc: String::new(),
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let backend = SwiftBackend;
    let files = backend.generate_bindings(&api, &cfg).expect("generation must succeed");

    let bindings_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .expect("must have swift file");
    let content = &bindings_file.content;

    assert!(
        content.contains("public func getLanguage(name: String) throws -> Language"),
        "getLanguage forwarder must be emitted for opaque return type. Content:\n{}",
        content
    );
}

/// General regression for task #541: every public type the Swift emitter puts into
/// `RustBridge` must also be reachable from the `Xberg` module — either as a
/// `public typealias X = RustBridge.X` (opaque handle) or a first-class
/// `public struct X` (Codable DTO).
///
/// Root cause: opaque handle types with methods (structs whose fields are all
/// private — registries, compiled validators, counters, …) were only aliased
/// when the crate happened to declare unrelated `[crates.swift].capsule_types`
/// config. Crates without capsule config (the common case) left such types
/// nameable only via `RustBridge.X`, unreachable from the plain `import
/// RustBridge` in `Xberg.swift`.
///
/// This asserts the *general* rule by iterating every type in the surface
/// rather than hardcoding the previously-broken names, so it keeps guarding
/// the invariant however the mix of opaque/DTO shapes evolves.
#[test]
fn every_public_type_is_reachable_from_xberg_module() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let opaque_handle_with_methods = TypeDef {
        methods: vec![MethodDef {
            name: "lookup".into(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
            doc: String::new(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            trait_source: None,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        is_opaque: true,
        has_serde: false,
        ..make_type("HandleRegistry", vec![])
    };

    let opaque_handle_no_methods = TypeDef {
        is_opaque: true,
        has_serde: false,
        ..make_type("MarkerHandle", vec![])
    };

    let first_class_dto = TypeDef {
        has_serde: true,
        ..make_type(
            "Point",
            vec![
                make_field("x_coord", TypeRef::Primitive(PrimitiveType::I32), false),
                make_field("y_coord", TypeRef::Primitive(PrimitiveType::I32), false),
            ],
        )
    };

    // A serde struct whose field type is not first-class-representable (Path)
    // must fall through to a typealias instead of a native struct — still
    // reachable, just via the other emission path.
    let typealias_fallback_dto = TypeDef {
        has_serde: true,
        ..make_type("ConfigWithPath", vec![make_field("root", TypeRef::Path, false)])
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![
            opaque_handle_with_methods,
            opaque_handle_no_methods,
            first_class_dto,
            typealias_fallback_dto,
        ],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    // Deliberately no `[crates.swift]` capsule config — this must not matter.
    let files = SwiftBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with(".swift"))
        .expect("must have swift file")
        .content;

    for ty in &api.types {
        let typealias = format!("public typealias {0} = RustBridge.{0}", ty.name);
        let public_struct = format!("public struct {}", ty.name);
        assert!(
            content.contains(&typealias) || content.contains(&public_struct),
            "type `{}` (is_opaque={}, has_serde={}) is not reachable from the Xberg module — \
             missing both `{typealias}` and `{public_struct}`. Content:\n{content}",
            ty.name,
            ty.is_opaque,
            ty.has_serde,
        );
    }
}

/// A `#[cfg]`-gated method must disappear from **both** sides swift emits, and an ungated one must
/// survive on both. The two sides derive their feature set independently — `gen_rust_crate::emit`
/// and `SwiftBackend::generate_bindings` each call `effective_swift_codegen_features` — so this
/// asserts the agreement, not just the drop: the Rust bridge declares the `extern "Rust"` symbol
/// and the Swift facade calls it, and a one-sided filter links against a symbol that is not there.
///
/// `excluded_default_features` is what makes the gate fail: `effective_swift_codegen_features`
/// widens the configured set with every feature the surface mentions, so a gated method is
/// *enabled* by default and only an explicit exclusion turns it off.
///
/// `client_constructor_body` is required here even though this test isn't about client
/// construction: an opaque type with methods only gets its methods rendered into the Swift
/// facade via `emit_client_class`, which is gated on `client_constructor_types` — without it,
/// the type surfaces only as a bare `RustBridge` typealias and no method identifier (gated or
/// not) ever reaches the `.swift` output for this assertion to inspect. ~keep
#[test]
fn swift_drops_a_cfg_gated_method_from_the_rust_bridge_and_the_swift_facade_together() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let mut client = make_type("StreamClient", vec![]);
    client.is_opaque = true;
    client.methods = vec![
        MethodDef {
            name: "ungated_ping".to_string(),
            receiver: Some(ReceiverKind::Ref),
            return_type: TypeRef::Primitive(PrimitiveType::U32),
            cfg: None,
            ..MethodDef::default()
        },
        MethodDef {
            name: "gated_stream".to_string(),
            receiver: Some(ReceiverKind::Ref),
            return_type: TypeRef::Primitive(PrimitiveType::U32),
            cfg: Some("feature = \"streaming\"".to_string()),
            ..MethodDef::default()
        },
    ];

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

    let toml = r#"
[workspace]
languages = ["swift"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.swift]
excluded_default_features = ["streaming"]
client_constructor_body.StreamClient = "Self { inner: ::demo::StreamClient::new() }"
"#;
    let parsed: NewAlefConfig = toml::from_str(toml).expect("test config must parse");
    let config = parsed.resolve().expect("test config must resolve").remove(0);

    let files = SwiftBackend.generate_bindings(&api, &config).unwrap();
    let rust_bridge = files
        .iter()
        .find(|file| {
            file.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("packages/swift/rust/src/lib.rs")
        })
        .expect("generated Rust bridge file must exist");
    let swift_all: String = files
        .iter()
        .filter(|file| file.path.to_string_lossy().ends_with(".swift"))
        .map(|file| file.content.as_str())
        .collect::<Vec<_>>()
        .join("\n");

    assert!(
        rust_bridge.content.contains("ungated_ping"),
        "the ungated control must still reach the Rust bridge:\n{}",
        rust_bridge.content
    );
    assert!(
        !rust_bridge.content.contains("gated_stream"),
        "an excluded-feature method must not be declared or shimmed in the Rust bridge:\n{}",
        rust_bridge.content
    );

    // Swift renames on the way out, so compare case-insensitively rather than guessing the
    // exact casing the mapper picks. ~keep
    let swift_lower = swift_all.to_lowercase();
    assert!(
        swift_lower.contains("ungatedping") || swift_lower.contains("ungated_ping"),
        "the ungated control must still reach the Swift facade:\n{swift_all}"
    );
    assert!(
        !swift_lower.contains("gatedstream") && !swift_lower.contains("gated_stream"),
        "the Swift facade must not call an extern the Rust bridge dropped:\n{swift_all}"
    );
}
