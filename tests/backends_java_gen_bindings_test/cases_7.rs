use super::*;

/// Regression test for a Java visitor `context_type` carrying a Rust lifetime parameter (e.g.
/// `NodeContext<'a>`): a lifetime parameter alone must not exclude the type from the binding
/// surface, or the visitor pattern silently stops resolving (`resolve_visitor_generation` fails
/// to find `context_type` in `api.types`), leaving `VisitorBridge.java` unemitted with nothing
/// surfaced to the caller. See `JavaBackend::effective_exclude_types` / `lifetime_bound_type_names`.
#[test]
fn options_field_visitor_context_type_with_lifetime_params_is_still_bound() {
    let backend = JavaBackend;

    let field = |name: &str, ty: TypeRef| FieldDef {
        version: Default::default(),
        name: name.to_string(),
        ty,
        optional: false,
        default: None,
        doc: String::new(),
        sanitized: false,
        is_boxed: false,
        type_rust_path: None,
        cfg: None,
        typed_default: None,
        core_wrapper: alef::core::ir::CoreWrapper::None,
        vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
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
    };
    let record = |name: &str, fields: Vec<FieldDef>, has_lifetime_params: bool| TypeDef {
        name: name.to_string(),
        rust_path: format!("test_lib::{name}"),
        original_rust_path: String::new(),
        fields,
        methods: vec![],
        is_opaque: false,
        is_clone: true,
        is_copy: false,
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
        doc: String::new(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            // `NodeContext<'a>` in the wild: a zero-copy context struct whose lifetime is
            // erased at the C ABI and whose fields are already owned values in the IR.
            record("VisitContext", vec![field("path", TypeRef::String)], true),
            record(
                "WorkConfig",
                vec![
                    field("hook", TypeRef::Named("CallbackHandle".to_string())),
                    field("mode", TypeRef::String),
                ],
                false,
            ),
            record("WorkResult", vec![field("text", TypeRef::String)], false),
            TypeDef {
                name: "Callback".to_string(),
                rust_path: "test_lib::Callback".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "inspect".to_string(),
                    params: vec![
                        ParamDef {
                            name: "context".to_string(),
                            ty: TypeRef::Named("VisitContext".to_string()),
                            optional: false,
                            default: None,
                            sanitized: false,
                            typed_default: None,
                            is_ref: true,
                            is_mut: false,
                            newtype_wrapper: None,
                            original_type: None,
                            map_is_ahash: false,
                            map_key_is_cow: false,
                            vec_inner_is_ref: false,
                            map_is_btree: false,
                            core_wrapper: alef::core::ir::CoreWrapper::None,
                        },
                        ParamDef {
                            name: "label".to_string(),
                            ty: TypeRef::String,
                            optional: false,
                            default: None,
                            sanitized: false,
                            typed_default: None,
                            is_ref: true,
                            is_mut: false,
                            newtype_wrapper: None,
                            original_type: None,
                            map_is_ahash: false,
                            map_key_is_cow: false,
                            vec_inner_is_ref: false,
                            map_is_btree: false,
                            core_wrapper: alef::core::ir::CoreWrapper::None,
                        },
                    ],
                    return_type: TypeRef::Named("FlowDecision".to_string()),
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: None,
                    doc: String::new(),
                    receiver: Some(ReceiverKind::RefMut),
                    cfg: None,
                    sanitized: false,
                    trait_source: None,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    has_default_impl: true,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    version: Default::default(),
                }],
                is_opaque: false,
                is_clone: false,
                is_copy: false,
                is_trait: true,
                has_default: false,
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
            },
        ],
        functions: vec![FunctionDef {
            name: "process_html".to_string(),
            rust_path: "test_lib::process_html".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "html".to_string(),
                    ty: TypeRef::String,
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
                },
                ParamDef {
                    name: "config".to_string(),
                    ty: TypeRef::Named("WorkConfig".to_string()),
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
                },
            ],
            return_type: TypeRef::Named("WorkResult".to_string()),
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
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "FlowDecision".to_string(),
            rust_path: "test_lib::FlowDecision".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    name: "Proceed".to_string(),
                    is_default: true,
                    ..EnumVariant::default()
                },
                EnumVariant {
                    name: "DropNode".to_string(),
                    ..EnumVariant::default()
                },
                EnumVariant {
                    name: "ReplaceWith".to_string(),
                    fields: vec![field("value", TypeRef::String)],
                    is_tuple: true,
                    ..EnumVariant::default()
                },
            ],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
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

    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "com.example"

[[crates.trait_bridges]]
trait_name = "Callback"
type_alias = "CallbackHandle"
bind_via = "options_field"
options_type = "WorkConfig"
options_field = "hook"
context_type = "VisitContext"
result_type = "FlowDecision"
"#,
    );

    let files = backend
        .generate_bindings(&api, &config)
        .expect("java generation must succeed");

    // The context type itself must still be emitted as a plain IR-derived record...
    let context = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("VisitContext.java"))
        .expect("lifetime-bound context type must still be emitted as a Java record");
    assert!(context.content.contains("public record VisitContext"));

    // ...and the visitor pattern built on top of it must still resolve and emit its trio of support
    // files, all carrying the alef marker so a dropped pattern is swept as an orphan, not dangling.
    let visitor = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Callback.java"))
        .expect("visitor interface must still be emitted for a lifetime-bound context type");
    assert!(visitor.content.contains("public interface Callback"));
    assert!(
        visitor.carries_alef_marker(),
        "visitor interface must carry the alef marker"
    );

    let result = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("FlowDecision.java"))
        .expect("visitor result enum must still be emitted for a lifetime-bound context type");
    assert!(result.content.contains("public sealed interface FlowDecision"));
    assert!(
        result.carries_alef_marker(),
        "visitor result type must carry the alef marker"
    );

    let bridge = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("VisitorBridge.java"))
        .expect("VisitorBridge.java must still be emitted for a lifetime-bound context type");
    assert!(
        bridge.carries_alef_marker(),
        "VisitorBridge.java must carry the alef marker"
    );
}

#[test]
fn test_facade_no_java_lang_imports() {
    let backend = JavaBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![FieldDef {
                version: Default::default(),
                name: "value".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                doc: "Test value".to_string(),
                sanitized: false,
                is_boxed: false,
                type_rust_path: None,
                cfg: None,
                typed_default: None,
                core_wrapper: alef::core::ir::CoreWrapper::None,
                vec_inner_core_wrapper: alef::core::ir::CoreWrapper::None,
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
            }],
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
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
            doc: "Test config".to_string(),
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

    let config = make_test_config("com.example");
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generation failed: {:?}", result);
    let files = result.unwrap();

    let facade_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TestLibRs.java"))
        .expect("TestLibRs.java (facade) must be emitted");
    let content = &facade_file.content;

    assert!(
        !content.contains("import java.lang."),
        "Facade must NOT contain any 'import java.lang.*' (auto-imported by JLS), got:\n{content}"
    );

    if content.contains("List<") {
        assert!(
            content.contains("import java.util.List;"),
            "Facade must import List from java.util, got:\n{content}"
        );
    }
    if content.contains("Optional<") {
        assert!(
            content.contains("import java.util.Optional;"),
            "Facade must import Optional from java.util, got:\n{content}"
        );
    }
}

/// Regression test: streaming adapter item types must have _to_json handles in NativeLib, even if
/// has_serde=false in the IR (due to cfg gating), or generated code fails with "cannot find symbol".
#[test]
fn test_streaming_adapter_item_to_json_handle_emitted_unconditionally() {
    let backend = JavaBackend;

    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "crawl_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "kcrawl"

[crates.java]
package = "dev.kreuzberg.kreuzcrawl"

[[crates.adapters]]
name = "crawl"
pattern = "streaming"
core_path = "crawl"
owner_type = "CrawlEngine"
item_type = "CrawlEvent"
request_type = "crawl_lib::CrawlRequest"

[[crates.adapters.params]]
name = "request"
type = "CrawlRequest"
"#,
    );

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "crawl_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "CrawlEngine".to_string(),
                rust_path: "crawl_lib::CrawlEngine".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "crawl".to_string(),
                    params: vec![],
                    return_type: TypeRef::Unit,
                    original_return_type: None,
                    is_async: true,
                    is_static: false,
                    error_type: None,
                    doc: String::new(),
                    sanitized: false,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    receiver: Some(ReceiverKind::Ref),
                    cfg: None,
                    trait_source: None,
                    has_default_impl: false,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    version: Default::default(),
                }],
                is_opaque: true,
                is_clone: false,
                is_copy: false,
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
                doc: String::new(),
                cfg: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            },
            TypeDef {
                name: "CrawlEvent".to_string(),
                rust_path: "crawl_lib::CrawlEvent".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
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
                doc: String::new(),
                cfg: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            },
            TypeDef {
                name: "CrawlRequest".to_string(),
                rust_path: "crawl_lib::CrawlRequest".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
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
                doc: String::new(),
                cfg: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_variant_wrapper: false,
                has_lifetime_params: false,
                has_private_fields: false,
                private_fields: Vec::new(),
                version: Default::default(),
            },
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

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generation failed: {:?}", result);
    let files = result.unwrap();

    let native_lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("NativeLib"))
        .expect("NativeLib.java must be emitted");

    assert!(
        native_lib.content.contains("KCRAWL_CRAWL_EVENT_TO_JSON"),
        "NativeLib must emit KCRAWL_CRAWL_EVENT_TO_JSON MethodHandle for streaming item type CrawlEvent, even with has_serde=false. Got:\n{}",
        native_lib.content
    );

    assert!(
        native_lib.content.contains("KCRAWL_CRAWL_REQUEST_FROM_JSON"),
        "NativeLib must emit KCRAWL_CRAWL_REQUEST_FROM_JSON MethodHandle for streaming request type CrawlRequest. Got:\n{}",
        native_lib.content
    );
}

/// Without `untagged_union_text_types` configured, no `text()` method appears.
#[test]
fn java_untagged_wrapper_without_text_types_does_not_emit_text_method() {
    let backend = JavaBackend;
    let config = make_test_config("dev.test");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![make_assistant_content_enum()],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: vec![],
    };

    let files = backend.generate_bindings(&api, &config).unwrap();
    let content_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("AssistantContent.java"))
        .expect("AssistantContent.java must be emitted");

    assert!(
        content_file.content.contains("class AssistantContent"),
        "wrapper class must be present"
    );
    assert!(
        !content_file.content.contains("public String text()"),
        "text() must NOT be emitted when untagged_union_text_types is empty:\n{}",
        content_file.content
    );
}

/// With `untagged_union_text_types = ["AssistantContent"]`, a `text()` method
/// is emitted with the correct JSON-string and JSON-array branches.
#[test]
fn java_untagged_wrapper_with_text_types_emits_text_method() {
    let backend = JavaBackend;
    let config = resolved_with_text_types(&["AssistantContent"]);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![make_assistant_content_enum()],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: vec![],
    };

    let files = backend.generate_bindings(&api, &config).unwrap();
    let content_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("AssistantContent.java"))
        .expect("AssistantContent.java must be emitted");

    let src = &content_file.content;
    assert!(src.contains("public String text()"), "text() must be emitted:\n{src}");
    assert!(src.contains("value.isTextual()"), "must handle JSON string:\n{src}");
    assert!(src.contains("value.isArray()"), "must handle JSON array:\n{src}");
    assert!(
        src.contains("\"text\".equals(typeNode.asText())"),
        "must filter by type=text:\n{src}"
    );
    assert!(
        src.contains("return \"\";"),
        "must return empty string as fallback:\n{src}"
    );
}
