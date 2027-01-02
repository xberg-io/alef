use alef::backends::kotlin::{KotlinBackend, emit_enum_pub, emit_error_type_pub, emit_type_pub};
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, CoreWrapper, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, TypeDef, TypeRef,
};

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_config() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"
"#,
    )
}

fn make_config_kotlin_native() -> ResolvedCrateConfig {
    resolved_one(
        r#"
[workspace]
languages = ["kotlin", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.kotlin]
package = "dev.sample_crate"
target = "native"
"#,
    )
}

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

fn make_param(name: &str, ty: TypeRef) -> ParamDef {
    ParamDef {
        name: name.to_string(),
        ty,
        optional: false,
        default: None,
        sanitized: false,
        typed_default: None,
        is_ref: false,
        is_mut: false,
        newtype_wrapper: None,
        original_type: None,
        map_is_ahash: false,
        map_key_is_cow: false,
        vec_inner_is_ref: false,
        map_is_btree: false,
        core_wrapper: alef::core::ir::CoreWrapper::None,
    }
}

fn make_type(name: &str, fields: Vec<FieldDef>) -> TypeDef {
    TypeDef {
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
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
    }
}

#[test]
fn struct_emits_data_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "Point",
            vec![
                make_field("x_coord", TypeRef::Primitive(PrimitiveType::I32), false),
                make_field("y_coord", TypeRef::Primitive(PrimitiveType::I32), false),
            ],
        )],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    assert_eq!(files.len(), 1);
    let content = &files[0].content;
    assert!(
        content.contains("package dev.sample_crate"),
        "missing package: {content}"
    );
    assert!(
        content.contains("typealias Point = dev.sample_crate.Point"),
        "missing typealias for Point: {content}"
    );
}

#[test]
fn function_emits_object_member() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "greet_user".into(),
            rust_path: "demo::greet_user".into(),
            original_rust_path: String::new(),
            params: vec![make_param("user_name", TypeRef::String)],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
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

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("object DemoCrate {"),
        "missing object wrapper: {content}"
    );
    assert!(content.contains("fun greetUser(userName: String): Int"));
    assert!(
        content.contains("Bridge.greetUser(userName)"),
        "missing Native bridge call: {content}"
    );
}

#[test]
fn unit_enum_emits_enum_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Status".into(),
            rust_path: "demo::Status".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Active".into(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Inactive".into(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: false,
                    serde_rename: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    is_tuple: false,
                    sensitive: false,
                    originally_had_data_fields: false,
                    cfg: None,
                    version: Default::default(),
                },
            ],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,

            is_copy: false,
            has_serde: false,
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("typealias Status = dev.sample_crate.Status"),
        "missing typealias for Status enum: {content}"
    );
}

#[test]
fn optional_field_uses_kotlin_nullable() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_type(
            "Maybe",
            vec![make_field("value", TypeRef::Optional(Box::new(TypeRef::String)), false)],
        )],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("typealias Maybe = dev.sample_crate.Maybe"),
        "missing typealias for Maybe: {content}"
    );
}

#[test]
fn async_function_emits_suspend() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "fetch".into(),
            rust_path: "demo::fetch".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: true,
            error_type: None,
            doc: String::new(),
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

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(content.contains("suspend fun fetch()"), "missing suspend: {content}");
    assert!(
        content.contains("withContext(Dispatchers.IO)"),
        "missing withContext: {content}"
    );
    assert!(
        content.contains("Bridge.fetch()"),
        "missing Native bridge call: {content}"
    );
}

#[test]
fn unit_error_variant_emits_sealed_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ApiError".into(),
            rust_path: "demo::ApiError".into(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "NotFound".into(),
                    error_code: None,
                    message_template: Some("Resource not found".into()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: String::new(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "Timeout".into(),
                    error_code: None,
                    message_template: Some("Request timed out".into()),
                    fields: vec![],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: true,
                    is_tuple: false,
                    doc: String::new(),
                },
            ],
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

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("typealias ApiErrorException = dev.sample_crate.ApiErrorException"),
        "missing error typealias: {content}"
    );
}

#[test]
fn error_variant_with_fields_emits_data_class() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ParseError".into(),
            rust_path: "demo::ParseError".into(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "InvalidFormat".into(),
                error_code: None,
                message_template: Some("Invalid format at line {0}".into()),
                fields: vec![make_field("line_number", TypeRef::Primitive(PrimitiveType::I32), false)],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: false,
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

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("typealias ParseErrorException = dev.sample_crate.ParseErrorException"),
        "missing error typealias: {content}"
    );
}

#[test]
fn error_sealed_class_with_methods_emits_abstract_properties() {
    use alef::core::ir::ReceiverKind;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "ApiError".into(),
            rust_path: "demo::ApiError".into(),
            original_rust_path: String::new(),
            variants: vec![ErrorVariant {
                doc_hidden: false,
                name: "NotFound".into(),
                error_code: None,
                message_template: Some("not found".into()),
                fields: vec![],
                has_source: false,
                has_from: false,
                is_transparent: false,
                is_unit: true,
                is_tuple: false,
                doc: String::new(),
            }],
            doc: String::new(),
            methods: vec![
                MethodDef {
                    name: "status_code".into(),
                    params: vec![],
                    return_type: TypeRef::Primitive(PrimitiveType::U16),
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
                },
                MethodDef {
                    name: "is_transient".into(),
                    params: vec![],
                    return_type: TypeRef::Primitive(PrimitiveType::Bool),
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
                },
                MethodDef {
                    name: "error_type".into(),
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
                },
            ],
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

    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_error_type_pub(api.errors.first().unwrap(), &mut out, &mut imports);

    assert!(
        out.contains("open val statusCode: Short = 0"),
        "missing statusCode open property: {out}"
    );
    assert!(
        out.contains("open val isTransient: Boolean = false"),
        "missing isTransient open property: {out}"
    );
    assert!(
        out.contains("open val errorType: String = \"\""),
        "missing errorType open property: {out}"
    );
}

#[test]
fn function_imports_native_facade() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "ping".into(),
            rust_path: "demo::ping".into(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: String::new(),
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

    let files = KotlinBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("import dev.sample_crate.DemoCrate as Bridge"),
        "missing Java facade import alias: {content}"
    );
}

/// Streaming adapters (pattern = `streaming`) owned by a client type must appear
/// as `Flow<T>` methods (using `callbackFlow`) on the generated Kotlin
/// `DefaultClient` class. The previous implementation emitted an `Iterator<T>`
/// delegation; it is now replaced with a coroutine-native `Flow<T>` wrapper that
/// calls the three JNI native methods (`native{Owner}{Adapter}Start/Next/Free`) emitted on the Java facade class.
#[test]
fn streaming_adapter_emits_flow_method_on_client_class() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"
"#,
    );

    let chat_method = MethodDef {
        name: "chat".into(),
        params: vec![],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: true,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: None,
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
    };
    let client_type = TypeDef {
        name: "DefaultClient".into(),
        rust_path: "demo::DefaultClient".into(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![chat_method],
        is_opaque: true,
        is_clone: false,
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
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![client_type],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let client_file = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("DefaultClient.kt"));
    let content = client_file.map(|f| f.content.as_str()).unwrap_or("");
    assert!(
        content.contains("fun chatStream("),
        "expected chatStream method on DefaultClient: {content}"
    );
    assert!(
        content.contains("Flow<ChatCompletionChunk>"),
        "expected Flow<ChatCompletionChunk> return type: {content}"
    );
    assert!(
        !content.contains("Iterator<ChatCompletionChunk>"),
        "must not emit Iterator<ChatCompletionChunk> any more: {content}"
    );
    assert!(
        content.contains("inner.chatStream(req).use { items ->"),
        "chatStream must drain the Java facade's stream: {content}"
    );
    assert!(
        !content.contains("Bridge.nativeDefaultClientChatStream"),
        "the Java facade has no native start/next/free methods: {content}"
    );
    assert!(
        !content.contains("suspend fun chatStream"),
        "chatStream must not be suspend: {content}"
    );
    assert!(
        content.contains("import kotlinx.coroutines.flow.Flow"),
        "expected Flow import: {content}"
    );
    assert!(
        content.contains("import kotlinx.coroutines.flow.flowOn"),
        "expected flowOn import: {content}"
    );
}

/// Snapshot the generated `DefaultClient.kt` for a streaming adapter so that
/// the exact emitted source is pinned and regressions are caught.
#[test]
fn snapshot_streaming_flow_default_client_kt() {
    use alef::core::ir::MethodDef;

    let config = resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"
"#,
    );

    let chat_method = MethodDef {
        name: "chat".into(),
        params: vec![],
        return_type: TypeRef::String,
        original_return_type: None,
        is_async: true,
        is_static: false,
        error_type: None,
        doc: String::new(),
        receiver: None,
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
    };
    let client_type = TypeDef {
        name: "DefaultClient".into(),
        rust_path: "demo::DefaultClient".into(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![chat_method],
        is_opaque: true,
        is_clone: false,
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
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![client_type],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let client_file = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("DefaultClient.kt"))
        .expect("DefaultClient.kt must be emitted");

    insta::assert_snapshot!("snapshot_streaming_flow_default_client_kt", &client_file.content);
}

#[test]
fn jvm_client_wrapper_filename_matches_single_client_class() {
    use alef::core::ir::MethodDef;

    let config = resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"
"#,
    );

    let client_type = TypeDef {
        name: "GraphQLRouteConfig".into(),
        rust_path: "demo::GraphQLRouteConfig".into(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![
            MethodDef {
                name: "path".into(),
                params: vec![make_param("path", TypeRef::String)],
                return_type: TypeRef::Named("GraphQLRouteConfig".into()),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: None,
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
            },
            MethodDef {
                name: "get_description".into(),
                params: vec![],
                return_type: TypeRef::Optional(Box::new(TypeRef::String)),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: None,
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
            },
        ],
        is_opaque: true,
        is_clone: false,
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
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![client_type],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();

    assert!(
        files
            .iter()
            .any(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("GraphQLRouteConfig.kt")),
        "single Kotlin wrapper class must be emitted in a matching file: {files:#?}"
    );
    assert!(
        !files
            .iter()
            .any(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("DefaultClient.kt")),
        "non-DefaultClient wrapper must not be emitted to DefaultClient.kt: {files:#?}"
    );
    let wrapper = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("GraphQLRouteConfig.kt"))
        .expect("GraphQLRouteConfig.kt should be generated");
    assert!(
        wrapper
            .content
            .contains("fun getDescription(): String? {\n        return inner.getDescription().orElse(null)\n    }"),
        "optional Java method returns must be unwrapped for Kotlin nullable APIs:\n{}",
        wrapper.content
    );
}

/// Regression test for the sample_router duplicate-class bug.
///
/// When an API surface has multiple opaque client types each with instance
/// methods (e.g. sample_router's `Router` and `GraphQLRouteConfig`), the Kotlin
/// backend MUST emit ONE FILE PER TYPE (`Router.kt`, `GraphQLRouteConfig.kt`)
/// — never a bundled `DefaultClient.kt` containing both classes. Bundling
/// invites stale-orphan duplication: if an older alef ran with only one
/// client type, it emitted `GraphQLRouteConfig.kt` directly; a later alef
/// version that bundled into `DefaultClient.kt` left the older per-type
/// file behind, producing a Kotlin redeclaration error.
#[test]
fn jvm_multiple_client_types_each_get_own_file() {
    use alef::core::ir::MethodDef;

    let config = resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"
"#,
    );

    fn opaque_with_method(name: &str, method: &str) -> TypeDef {
        TypeDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: method.into(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::U64),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: None,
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
            is_clone: false,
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
        }
    }

    let router = opaque_with_method("Router", "route_count");
    let graphql_config = opaque_with_method("GraphQLRouteConfig", "playground_enabled");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![router, graphql_config],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let names: Vec<&str> = files
        .iter()
        .filter_map(|f| f.path.file_name().and_then(|n| n.to_str()))
        .collect();

    assert!(
        names.contains(&"Router.kt"),
        "Router.kt must be emitted (one file per client type): {names:?}"
    );
    assert!(
        names.contains(&"GraphQLRouteConfig.kt"),
        "GraphQLRouteConfig.kt must be emitted (one file per client type): {names:?}"
    );
    assert!(
        !names.contains(&"DefaultClient.kt"),
        "DefaultClient.kt must NOT be emitted when no client type is literally named \
         `DefaultClient` — bundling unrelated classes into a single file causes stale-orphan \
         duplication when the client-type set changes between alef versions. Got: {names:?}"
    );

    let router_file = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("Router.kt"))
        .expect("Router.kt should exist");
    assert!(
        router_file.content.contains("class Router internal constructor"),
        "Router.kt must contain `class Router`: {}",
        router_file.content
    );
    assert!(
        !router_file.content.contains("class GraphQLRouteConfig"),
        "Router.kt must NOT contain `class GraphQLRouteConfig`: {}",
        router_file.content
    );

    let graphql_file = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("GraphQLRouteConfig.kt"))
        .expect("GraphQLRouteConfig.kt should exist");
    assert!(
        graphql_file
            .content
            .contains("class GraphQLRouteConfig internal constructor"),
        "GraphQLRouteConfig.kt must contain `class GraphQLRouteConfig`: {}",
        graphql_file.content
    );
    assert!(
        !graphql_file.content.contains("class Router"),
        "GraphQLRouteConfig.kt must NOT contain `class Router`: {}",
        graphql_file.content
    );
}

/// Regression test for the sample_router Router-unresolved bug.
///
/// When a type is listed in `[crates.java].exclude_types`, the Java backend
/// skips emitting `<Type>.java`. The Kotlin backend, in JVM mode, delegates to
/// the sibling Java facade — so emitting a Kotlin wrapper that imports the
/// missing `dev.<pkg>.<Type>` would fail to compile.
///
/// `effective_kotlin_exclude_types` therefore merges `[crates.java].exclude_types`
/// into the Kotlin client-type filter, keeping the two backends in lockstep
/// without forcing users to duplicate the same exclude in both TOML sections.
#[test]
fn jvm_client_wrapper_respects_java_exclude_types() {
    use alef::core::ir::MethodDef;

    let config = resolved_one(
        r#"
[workspace]
languages = ["kotlin", "java", "ffi"]

[[crates]]
name = "demo-crate"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "demo"

[crates.java]
package = "dev.sample_crate"
exclude_types = ["Router"]

[crates.kotlin]
package = "dev.sample_crate"
target = "jvm"
"#,
    );

    fn opaque(name: &str) -> TypeDef {
        TypeDef {
            name: name.into(),
            rust_path: format!("demo::{name}"),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "route_count".into(),
                params: vec![],
                return_type: TypeRef::Primitive(PrimitiveType::U64),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
                receiver: None,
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
            is_clone: false,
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
        }
    }

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![opaque("Router")],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend.generate_bindings(&api, &config).unwrap();
    let names: Vec<&str> = files
        .iter()
        .filter_map(|f| f.path.file_name().and_then(|n| n.to_str()))
        .collect();
    assert!(
        !names.contains(&"Router.kt"),
        "Router.kt MUST NOT be emitted when `Router` is in [crates.java].exclude_types — \
         the Java facade `dev.sample_crate.Router` is absent, so any Kotlin wrapper would \
         fail to compile with an unresolved import. Got: {names:?}"
    );
}

/// ~keep Every generated DTO carries this, matching the generated Java DTOs, so that a payload
/// gaining a field does not break older clients. The two wrapping tests below assert exact output,
/// so they have to account for it; they are about single-line vs multi-line bodies, not annotations.
const DTO_IGNORE_UNKNOWN: &str = "@com.fasterxml.jackson.annotation.JsonIgnoreProperties(ignoreUnknown = true)\n";

/// A data class with a single short field fits within 100 chars → ktfmt
/// collapses it to a single line. The emitter must produce the same output without a post-processing step.
#[test]
fn short_data_class_emits_single_line() {
    let ty = make_type(
        "Point",
        vec![make_field("x", TypeRef::Primitive(PrimitiveType::I32), false)],
    );
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);
    assert_eq!(
        out,
        format!("{DTO_IGNORE_UNKNOWN}data class Point(val x: Int)\n"),
        "short data class must be single-line: {out:?}"
    );
}

#[test]
fn optional_field_metadata_emits_one_nullable_marker() {
    let ty = make_type(
        "ConversionOptions",
        vec![make_field(
            "max_input_size",
            TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Usize))),
            true,
        )],
    );
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);

    assert!(
        out.contains("val maxInputSize: Long? = null"),
        "optional field must be nullable exactly once: {out}"
    );
    assert!(
        !out.contains("Long??"),
        "Kotlin has no double-nullable type syntax: {out}"
    );
}

/// A data class whose single-line form exceeds 100 chars must be emitted multi-line so ktfmt leaves it unchanged.
#[test]
fn long_data_class_emits_multi_line() {
    let fields = vec![
        make_field("total_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
        make_field("completed_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
        make_field("failed_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
        make_field("pending_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
        make_field("cancelled_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
        make_field("expired_request_count", TypeRef::Primitive(PrimitiveType::I64), false),
    ];
    let ty = make_type("BatchRequestCounts", fields);
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);
    assert!(
        out.starts_with(&format!("{DTO_IGNORE_UNKNOWN}data class BatchRequestCounts(\n")),
        "long data class must be multi-line: {out:?}"
    );
    assert!(
        out.contains("    val totalRequestCount: Long,"),
        "multi-line field must have trailing comma: {out:?}"
    );
    assert!(
        out.contains("    val expiredRequestCount: Long,\n)"),
        "last multi-line field must have trailing comma: {out:?}"
    );
}

fn make_enum_variant(name: &str, fields: Vec<FieldDef>) -> EnumVariant {
    EnumVariant {
        is_non_exhaustive: false,
        serde_untagged: false,
        name: name.to_string(),
        fields,
        doc: String::new(),
        is_default: false,
        serde_rename: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    }
}

fn make_error_variant(name: &str, fields: Vec<FieldDef>, message: &str) -> ErrorVariant {
    ErrorVariant {
        doc_hidden: false,
        name: name.to_string(),
        error_code: None,
        message_template: Some(message.to_string()),
        fields,
        has_source: false,
        has_from: false,
        is_transparent: false,
        is_unit: false,
        is_tuple: false,
        doc: String::new(),
    }
}

/// A sealed-class variant with a single short field fits within 100 chars →
/// emitted as a single line (matches ktfmt output).
#[test]
fn short_sealed_class_variant_emits_single_line() {
    let en = EnumDef {
        is_non_exhaustive: false,
        name: "MyEnum".into(),
        rust_path: "demo::MyEnum".into(),
        original_rust_path: String::new(),
        variants: vec![make_enum_variant(
            "Value",
            vec![make_field("_0", TypeRef::Primitive(PrimitiveType::I32), false)],
        )],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        is_copy: false,
        has_serde: false,
        has_default: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    };
    let mut out = String::new();
    emit_enum_pub(&en, &mut out, "dev.sample_crate", &[]);
    assert!(
        out.contains("    data class Value(val value: Int) : MyEnum()"),
        "short sealed-class variant must be single-line: {out:?}"
    );
    assert!(
        !out.contains("        val"),
        "single-line variant must not have indented fields: {out:?}"
    );
}

/// A sealed-class variant whose single-line form exceeds 100 chars is emitted
/// multi-line.
#[test]
fn long_sealed_class_variant_emits_multi_line() {
    let en = EnumDef {
        is_non_exhaustive: false,
        name: "SampleLlmError".into(),
        rust_path: "demo::SampleLlmError".into(),
        original_rust_path: String::new(),
        variants: vec![make_enum_variant(
            "ProviderError",
            vec![
                make_field("provider_name", TypeRef::String, false),
                make_field("status_code", TypeRef::Primitive(PrimitiveType::I32), false),
                make_field("message_detail", TypeRef::String, false),
                make_field("request_id", TypeRef::Optional(Box::new(TypeRef::String)), false),
            ],
        )],
        methods: vec![],
        doc: String::new(),
        cfg: None,
        serde_tag: None,
        serde_content: None,
        serde_untagged: false,
        serde_rename_all: None,
        rename_all_fields: None,
        is_copy: false,
        has_serde: false,
        has_default: false,
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    };
    let mut out = String::new();
    emit_enum_pub(&en, &mut out, "dev.sample_crate", &[]);
    assert!(
        out.contains("    data class ProviderError(\n"),
        "long sealed-class variant must be multi-line: {out:?}"
    );
    assert!(
        out.contains("        val providerName: String,"),
        "multi-line variant fields must have trailing comma: {out:?}"
    );
    assert!(
        out.contains("        val requestId: String?,\n    ) : SampleLlmError()"),
        "last multi-line variant field must have trailing comma: {out:?}"
    );
}

fn make_error_def(name: &str, variants: Vec<ErrorVariant>) -> ErrorDef {
    ErrorDef {
        exception_base: None,
        name: name.to_string(),
        rust_path: format!("demo::{name}"),
        original_rust_path: String::new(),
        variants,
        doc: String::new(),
        methods: vec![],
        binding_excluded: false,
        binding_exclusion_reason: None,
        version: Default::default(),
    }
}

/// An error variant with a single short field fits within 100 chars →
/// single-line emission.
#[test]
fn short_error_variant_emits_single_line() {
    let err = make_error_def(
        "ApiError",
        vec![make_error_variant(
            "NotFound",
            vec![make_field("code", TypeRef::Primitive(PrimitiveType::I32), false)],
            "not found {0}",
        )],
    );
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_error_type_pub(&err, &mut out, &mut imports);
    assert!(
        out.contains("    data class NotFound(val code: Int) : ApiError(\"not found $code\")"),
        "short error variant must be single-line: {out:?}"
    );
}

/// An error variant whose single-line form exceeds 100 chars is emitted
/// multi-line.
#[test]
fn long_error_variant_emits_multi_line() {
    let err = make_error_def(
        "SampleLlmException",
        vec![make_error_variant(
            "ProviderRateLimitExceeded",
            vec![
                make_field("provider_name", TypeRef::String, false),
                make_field("retry_after_seconds", TypeRef::Primitive(PrimitiveType::I64), false),
                make_field("request_id", TypeRef::Optional(Box::new(TypeRef::String)), false),
            ],
            "rate limit exceeded for provider {0}",
        )],
    );
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_error_type_pub(&err, &mut out, &mut imports);
    assert!(
        out.contains("    data class ProviderRateLimitExceeded(\n"),
        "long error variant must be multi-line: {out:?}"
    );
    assert!(
        out.contains("        val providerName: String,"),
        "multi-line error variant fields must have trailing comma: {out:?}"
    );
    assert!(
        out.contains("        val requestId: String?,\n    ) : SampleLlmException("),
        "last multi-line error variant field must have trailing comma: {out:?}"
    );
}

/// Regression for #986: a field-level `alef(skip)` on an error variant sets `binding_excluded`.
/// The extract sanitizer rewrites an unresolvable `UpstreamError` to the `String` placeholder, but
/// the sealed error must omit the field rather than declare `val upstream: String?`.
#[test]
fn binding_excluded_error_variant_field_is_omitted() {
    let mut skipped = make_field("upstream", TypeRef::String, true);
    skipped.binding_excluded = true;
    skipped.sanitized = true;
    skipped.original_type = Some("UpstreamError".to_string());
    let err = make_error_def(
        "LiteLlmError",
        vec![make_error_variant(
            "Upstream",
            vec![
                make_field("message", TypeRef::String, false),
                skipped,
                make_field("status_code", TypeRef::Primitive(PrimitiveType::I32), false),
            ],
            "provider call failed",
        )],
    );
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_error_type_pub(&err, &mut out, &mut imports);

    assert!(
        out.contains("data class Upstream("),
        "reported variant must be emitted: {out:?}"
    );
    assert!(
        out.contains("val message: String"),
        "visible field must remain: {out:?}"
    );
    assert!(
        out.contains("val statusCode: Int"),
        "visible field must remain: {out:?}"
    );
    assert!(
        !out.contains("upstream"),
        "binding-excluded error field must be omitted entirely: {out:?}"
    );
    assert!(
        !out.contains("String?"),
        "binding-excluded error field must not surface as the sanitizer's String?: {out:?}"
    );
}

#[test]
fn native_dto_names_its_omitted_instance_methods() {
    use alef::core::ir::ReceiverKind;

    let ty = {
        let mut t = make_type(
            "AssistantMessage",
            vec![
                make_field("content", TypeRef::String, false),
                make_field("text", TypeRef::Optional(Box::new(TypeRef::String)), true),
            ],
        );
        t.methods = vec![
            MethodDef {
                name: "text".to_string(),
                params: vec![],
                return_type: TypeRef::Optional(Box::new(TypeRef::String)),
                original_return_type: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                is_static: false,
                is_async: false,
                error_type: None,
                doc: "Get the text output".to_string(),
                sanitized: false,
                trait_source: None,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
            MethodDef {
                name: "output_images".to_string(),
                params: vec![],
                return_type: TypeRef::Vec(Box::new(TypeRef::Named("ImageUrl".to_string()))),
                original_return_type: None,
                receiver: Some(ReceiverKind::Ref),
                cfg: None,
                is_static: false,
                is_async: false,
                error_type: None,
                doc: String::new(),
                sanitized: false,
                trait_source: None,
                returns_ref: false,
                returns_cow: false,
                return_newtype_wrapper: None,
                has_default_impl: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
        ];
        t
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        functions: vec![],
        types: vec![ty.clone()],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = KotlinBackend
        .generate_bindings(&api, &make_config_kotlin_native())
        .unwrap();
    let content = &files[0].content;

    assert!(
        content.contains("data class AssistantMessage"),
        "DTO should be a data class for Kotlin native target"
    );

    // Nothing defines an object for the methods to call, so they are named, not emitted.
    assert!(!content.contains("nativeInterop"), "undefined shim: {content}");
    for method in ["text", "output_images"] {
        assert!(
            content.contains(&format!("`AssistantMessage.{method}` is not generated")),
            "the omission of {method} should be named: {content}"
        );
    }
}

/// `object` is a Kotlin *hard* keyword: `val object: String` and `fun object(...)` are both
/// parse errors, in every position, with no contextual relaxation. Backticks rather than a
/// trailing underscore because backticks are pure syntax — the property is still named
/// `object`, so the JVM getter, the Jackson property and the JNI symbol all keep the name a
/// rename would have moved.
#[test]
fn should_backtick_escape_a_kotlin_hard_keyword_property() {
    let ty = make_type("Payload", vec![make_field("object", TypeRef::String, false)]);
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);

    assert!(
        out.contains("val `object`: String"),
        "keyword property must be escaped: {out}"
    );
    assert!(!out.contains("val object:"), "the bare keyword must not survive: {out}");
    assert!(
        !out.contains("object_"),
        "Kotlin must not use the trailing-underscore rename: {out}"
    );
}

/// The consistency half. `emit_data_class` only emits `@JsonProperty` when the Rust field
/// carries `#[serde(rename)]`; without one, Jackson derives the JSON key from the Kotlin
/// property name. Backticks leave that name as `object`, so the wire key is unchanged and no
/// annotation is needed — a rename to `object_` would silently have moved the key instead.
#[test]
fn should_keep_the_json_wire_key_when_a_kotlin_keyword_property_is_escaped() {
    let ty = make_type("Payload", vec![make_field("object", TypeRef::String, false)]);
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);

    assert!(
        !out.contains("JsonProperty"),
        "an unrenamed field needs no @JsonProperty; the escaped name still reads `object`: {out}"
    );
    assert!(
        out.matches("`object`").count() >= 1 && !out.contains("\"object_\""),
        "the escape must not reach the wire key: {out}"
    );
}

/// Method and parameter positions were the gap: field names were escaped, `fun`/parameter
/// names were not, so the same keyword broke depending only on where it appeared.
#[test]
fn should_backtick_escape_a_kotlin_hard_keyword_function_and_parameter() {
    let f = FunctionDef {
        name: "object".to_string(),
        params: vec![make_param("when", TypeRef::String)],
        return_type: TypeRef::String,
        ..Default::default()
    };
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    alef::backends::kotlin::emit_function_jvm(&f, &mut out, &mut imports, "dev.sample_crate");

    assert!(
        out.contains("fun `object`("),
        "keyword function name must be escaped: {out}"
    );
    assert!(
        out.contains("`when`: String"),
        "keyword parameter must be escaped: {out}"
    );
    assert!(!out.contains("fun object("), "the bare keyword must not survive: {out}");
}

/// Negative control, and the reason the backend's escape set is narrower than the docs gate's.
/// `get` is a Kotlin *soft* keyword — the grammar's `simpleIdentifier` production lists it, so
/// Kotlin accepts `val get` / `fun get` bare. Escaping it would rename a public member that
/// compiles fine today, so the backend deliberately leaves it alone.
#[test]
fn should_not_escape_kotlin_soft_keyword_get() {
    let ty = make_type("Registry", vec![make_field("get", TypeRef::String, false)]);
    let mut out = String::new();
    let mut imports = std::collections::BTreeSet::new();
    emit_type_pub(&ty, &mut out, &mut imports);

    assert!(out.contains("val get: String"), "soft keyword must stay bare: {out}");
    assert!(
        !out.contains("`get`"),
        "soft keyword must not be backtick-escaped: {out}"
    );
}
