use super::*;

/// A `has_default = true` type whose field type is NOT in `exclude_types` but IS
/// non-convertible (because the field type is absent from the surface) must receive
/// `#[derive(Default)]`, NOT the delegating `impl Default` that calls
/// `<core::T as Default>::default().into()`. The delegating impl requires
/// `From<core::T>` to exist; when the type is not in the convertible set that
/// impl is not generated, causing E0277 at binding crate compile time.
#[test]
fn has_default_non_convertible_type_derives_default_not_delegating_impl() {
    let backend = WasmBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ServerConfig".to_string(),
            rust_path: "test_lib::ServerConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                make_field("timeout", TypeRef::Primitive(PrimitiveType::U32), false),
                make_field("internal", TypeRef::Named("ExternalHandle".to_string()), false),
            ],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: true,
            has_stripped_cfg_fields: false,
            is_return_type: false,
            serde_rename_all: None,
            has_serde: false,
            serde_container_default: false,
            serde_deserialization: Default::default(),
            serde_container_conversion: Default::default(),
            super_traits: vec![],
            doc: String::new(),
            cfg: None,
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_config();

    let result = backend
        .generate_bindings(&api, &config)
        .expect("generate_bindings must succeed");
    let lib_file = result
        .iter()
        .find(|f| f.path.ends_with("lib.rs"))
        .expect("lib.rs must be generated");
    let content = &lib_file.content;

    assert!(
        !content.contains("<test_lib::ServerConfig as Default>::default().into()"),
        "non-convertible has_default type must NOT emit delegating Default impl; got:\n{content}"
    );
    // #[derive(Default)] must be present on the struct.
    let struct_section = content.split("pub struct WasmServerConfig").next().unwrap_or("");
    assert!(
        struct_section.contains("Default"),
        "non-convertible has_default type must derive Default; struct header:\n{struct_section}"
    );
}

/// Negative control for the above: a field whose type DOES have a corresponding `TypeDef` in the
/// API surface must be bound normally — no exclusion, no omission marker. This is the
/// revert-check: if the unknown-type detection in `cfg::first_unknown_named_type` regresses to
/// treating every `Named` type as unbound, this test fails because `pages` and `PageConfig` would be wrongly dropped.
#[test]
fn field_referencing_a_known_named_type_is_not_treated_as_unbound() {
    let backend = WasmBackend;

    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "ExtractionConfig".to_string(),
                rust_path: "test_lib::ExtractionConfig".to_string(),
                fields: vec![make_field("pages", TypeRef::Named("PageConfig".to_string()), true)],
                is_clone: true,
                has_default: true,
                ..Default::default()
            },
            TypeDef {
                name: "PageConfig".to_string(),
                rust_path: "test_lib::PageConfig".to_string(),
                fields: vec![make_field(
                    "include_page_breaks",
                    TypeRef::Primitive(PrimitiveType::Bool),
                    false,
                )],
                is_clone: true,
                has_default: true,
                ..Default::default()
            },
        ],
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &make_config())
        .expect("generate_bindings failed");
    let content = &files[0].content;

    assert!(
        content.contains("pub struct WasmPageConfig"),
        "the referenced type has its own TypeDef and must be bound normally:\n{content}"
    );
    assert!(
        content.contains("pages: Option<WasmPageConfig>"),
        "a field referencing a known type must keep its typed wrapper, not be dropped:\n{content}"
    );
    assert!(
        !content.contains("ALEF-OMITTED"),
        "no omission marker should appear when every referenced type is bound:\n{content}"
    );
}

/// The wasm binding already owns a `Bytes` field as `Vec<u8>`, so binding-to-core must move it.
/// Copying it per conversion permanently raises the linear-memory high-water mark (issue #1054).
#[test]
fn test_wasm_owned_bytes_field_conversion_moves_instead_of_copying() {
    let backend = WasmBackend;
    let typ = TypeDef {
        name: "Upload".to_string(),
        rust_path: "test_lib::Upload".to_string(),
        fields: vec![make_field("bytes", TypeRef::Bytes, true)],
        ..TypeDef::default()
    };
    let func = FunctionDef {
        name: "upload".to_string(),
        rust_path: "test_lib::upload".to_string(),
        params: vec![ParamDef {
            name: "input".to_string(),
            ty: TypeRef::Named("Upload".to_string()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![typ],
        functions: vec![func],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();
    let start = lib_rs
        .content
        .find("impl From<WasmAlefUploadData> for test_lib::Upload")
        .expect("Upload is an input type, so binding-to-core must be generated");
    let block = &lib_rs.content[start..];
    let block = &block[..block.find("\n}\n").expect("impl block must close")];
    assert!(
        block.contains("bytes: val.bytes.map(Into::into)"),
        "an owned Bytes field must move into core, got:\n{block}"
    );
    assert!(
        !block.contains(".to_vec()"),
        "an owned Bytes field must not copy, got:\n{block}"
    );
}

/// A `HashMap<String, Vec<u8>>` field (e.g. OCR `tessdata_bytes`) used to cross through
/// `serde_wasm_bindgen`'s per-byte sequence path, which copies one JS number per byte on every
/// conversion. It must be walked directly as an object/`Map` of `Uint8Array`s instead (issue
/// #1054). ~keep
#[test]
fn test_wasm_map_of_bytes_field_walks_js_object_without_serde() {
    let backend = WasmBackend;
    let typ = TypeDef {
        name: "OcrConfig".to_string(),
        rust_path: "test_lib::OcrConfig".to_string(),
        fields: vec![make_field(
            "tessdata_bytes",
            TypeRef::Map(Box::new(TypeRef::String), Box::new(TypeRef::Bytes)),
            false,
        )],
        ..TypeDef::default()
    };
    let func = FunctionDef {
        name: "configure".to_string(),
        rust_path: "test_lib::configure".to_string(),
        params: vec![ParamDef {
            name: "config".to_string(),
            ty: TypeRef::Named("OcrConfig".to_string()),
            ..ParamDef::default()
        }],
        return_type: TypeRef::Unit,
        ..FunctionDef::default()
    };
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![typ],
        functions: vec![func],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &make_config()).unwrap();
    let lib_rs = files.iter().find(|f| f.path.ends_with("lib.rs")).unwrap();

    let start = lib_rs
        .content
        .find("impl From<WasmAlefOcrConfigData> for test_lib::OcrConfig")
        .expect("OcrConfig is an input type, so binding-to-core must be generated");
    let block = &lib_rs.content[start..];
    let block = &block[..block.find("\n}\n").expect("impl block must close")];

    assert!(
        block.contains("tessdata_bytes: __alef_js_bytes_map(&val.tessdata_bytes)"),
        "a map-of-bytes field must be walked directly, got:\n{block}"
    );
    assert!(
        !block.contains("serde_wasm_bindgen::from_value(val.tessdata_bytes.clone())"),
        "a map-of-bytes field must not use serde_wasm_bindgen on the whole map, got:\n{block}"
    );
    assert!(
        lib_rs.content.contains("fn __alef_js_bytes_map(")
            && lib_rs.content.contains("js_sys::Uint8Array::new(&value).to_vec()"),
        "the generated crate must define the direct Uint8Array walk helper"
    );
}
