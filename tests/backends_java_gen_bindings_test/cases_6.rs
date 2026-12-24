use super::*;

#[test]
fn json_util_centralizes_from_json_deserialization() {
    let backend = JavaBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "SimpleDto".to_string(),
            rust_path: "test::SimpleDto".to_string(),
            original_rust_path: String::new(),
            fields: vec![FieldDef {
                version: Default::default(),
                name: "value".to_string(),
                ty: TypeRef::String,
                optional: false,
                default: None,
                doc: "Some value".to_string(),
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
            doc: "Simple DTO".to_string(),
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

    let config = make_test_config("dev.test");
    let files = backend.generate_bindings(&api, &config).expect("generation");

    let json_util = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("JsonUtil.java"))
        .expect("JsonUtil.java must be emitted");
    let util_content = &json_util.content;

    assert!(
        util_content.contains("public final class JsonUtil"),
        "JsonUtil class must be public final, got:\n{util_content}"
    );
    assert!(
        util_content.contains("public static <T> T fromJson(final String json, final Class<T> targetClass)"),
        "JsonUtil must have fromJson generic method, got:\n{util_content}"
    );

    let dto_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("SimpleDto.java"))
        .expect("SimpleDto.java must be emitted");
    let dto_content = &dto_file.content;

    assert!(
        !dto_content.contains("public static SimpleDto fromJson(String json)"),
        "Per-DTO fromJson must be removed (use JsonUtil instead), got:\n{dto_content}"
    );
}

#[test]
fn javadoc_sanitizes_rust_syntax() {
    let backend = JavaBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConfigHandle".to_string(),
            rust_path: "test::ConfigHandle".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: true,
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
            doc: r#"Configuration handle for processing.

This handle manages the `OutputFormat::None` output format internally.
Callers should never call `.unwrap()` directly — use the provided builder
pattern. When calling `Option::expect()` in Rust code, ensure proper error
handling. The underlying `self.format` field stores the configuration.

Related: `ConversionOptions::output_format` and `Result::unwrap_or()`."#
                .to_string(),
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

    let config = make_test_config("dev.test");
    let files = backend.generate_bindings(&api, &config).expect("generation");
    let dto_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("ConfigHandle.java"))
        .expect("ConfigHandle.java must be emitted");
    let content = &dto_file.content;

    assert!(
        content.contains("{@code OutputFormat.None}"),
        "Rust :: should become . in Javadoc, got:\n{content}"
    );
    assert!(
        !content.contains("OutputFormat::None"),
        "Rust :: should not appear in generated code, got:\n{content}"
    );

    // .unwrap() / .expect() should be sanitized (removed)
    assert!(
        !content.contains(".unwrap()"),
        ".unwrap() Rust idiom must be removed, got:\n{content}"
    );
    assert!(
        !content.contains(".expect("),
        ".expect() Rust idiom must be removed, got:\n{content}"
    );

    assert!(
        !content.contains("Result::unwrap_or()"),
        "Rust Result::unwrap_or() must become Result.orElse(), got:\n{content}"
    );
}

#[test]
fn test_trait_bridge_clear_fn_generates_correct_error_handling() {
    let backend = JavaBackend;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Validator".to_string(),
            rust_path: "test_lib::Validator".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
            is_opaque: false,
            is_clone: false,
            is_copy: false,
            doc: String::new(),
            cfg: None,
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
            binding_excluded: false,
            binding_exclusion_reason: None,
            is_variant_wrapper: false,
            has_lifetime_params: false,
            has_private_fields: false,
            private_fields: Vec::new(),
            version: Default::default(),
        }],
        functions: vec![FunctionDef {
            name: "clear_validators".to_string(),
            rust_path: "test_lib::clear_validators".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            error_type: Some("Error".to_string()),
            doc: "Clear all validators".to_string(),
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

# Configure trait bridge for test
[[crates.trait_bridges]]
trait_name = "Validator"
bind_via = "function_param"
clear_fn = "clear_validators"
"#,
    );

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generation failed: {:?}", result);
    let files = result.unwrap();
    let facade_result = backend.generate_public_api(&api, &config);
    assert!(
        facade_result.is_ok(),
        "public api generation failed: {:?}",
        facade_result
    );
    let facade_files = facade_result.unwrap();

    let facade_class = facade_files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TestLib.java"))
        .expect("TestLib.java must be emitted");
    let facade_content = &facade_class.content;
    assert!(
        facade_content.contains("public static void clearValidators()"),
        "public facade clearValidators method must exist, got:\n{facade_content}"
    );
    assert!(
        facade_content.contains("ValidatorBridge.clearValidators();"),
        "public facade must delegate clearValidators to ValidatorBridge, got:\n{facade_content}"
    );

    let generated_paths = files
        .iter()
        .map(|f| f.path.to_string_lossy().into_owned())
        .collect::<Vec<_>>()
        .join("\n");
    let bridge_class = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("ValidatorBridge.java"))
        .unwrap_or_else(|| panic!("ValidatorBridge.java must be emitted; generated files:\n{generated_paths}"));
    let content = &bridge_class.content;

    assert!(
        content.contains("public static void clearValidators()"),
        "clearValidators method must exist, got:\n{content}"
    );

    assert!(
        content.contains("MemorySegment outErr = arena.allocate(ValueLayout.ADDRESS)"),
        "Should allocate outErr buffer, got:\n{content}"
    );

    assert!(
        content.contains("outErr)"),
        "Should pass outErr to FFI invocation, got:\n{content}"
    );

    assert!(
        content.contains("if (rc != 0)"),
        "Should check rc != 0 for error, got:\n{content}"
    );

    assert!(
        content.contains("outErr.get(ValueLayout.ADDRESS, 0)"),
        "Should read error pointer from outErr, got:\n{content}"
    );

    assert!(
        content.contains("throw new RuntimeException(\"clearValidators: \" + msg)"),
        "Should throw exception on error, got:\n{content}"
    );

    assert!(
        content.contains("TEST_CLEAR_VALIDATOR"),
        "Should use singular TEST_CLEAR_VALIDATOR handle, got:\n{content}"
    );
}

#[test]
fn options_field_visitor_uses_trait_bridge_config_not_convert_literals() {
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
    let record = |name: &str, fields: Vec<FieldDef>| TypeDef {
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
        has_lifetime_params: false,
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
            record("VisitContext", vec![field("path", TypeRef::String)]),
            record(
                "WorkConfig",
                vec![
                    field("hook", TypeRef::Named("CallbackHandle".to_string())),
                    field("mode", TypeRef::String),
                ],
            ),
            record("WorkResult", vec![field("text", TypeRef::String)]),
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
    let main = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TestLibRs.java"))
        .expect("raw FFI class must be emitted");
    let main_content = &main.content;
    assert!(main_content.contains("if (config != null && config.hook() != null)"));
    assert!(main_content.contains("return processHtmlWithVisitorInternal(html, config);"));
    assert!(main_content.contains("private static WorkResult processHtmlWithVisitorInternal"));
    assert!(main_content.contains("new VisitorBridge(config.hook())"));
    assert!(main_content.contains("NativeLib.TEST_PROCESS_HTML"));
    assert!(main_content.contains("chtml"));
    assert!(main_content.contains("cconfig"));
    assert!(main_content.contains("NativeLib.TEST_WORK_CONFIG_FREE"));
    assert!(main_content.contains("NativeLib.TEST_WORK_RESULT_TO_JSON"));
    assert!(main_content.contains("NativeLib.TEST_WORK_RESULT_FREE"));
    assert!(main_content.contains("return MAPPER.readValue(readCStringBytes(jsonPtr), WorkResult.class);"));
    assert!(!main_content.contains("convertWithVisitorInternal"));
    assert!(!main_content.contains("ConversionOptions"));
    assert!(!main_content.contains("ConversionResult"));

    let visitor = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Callback.java"))
        .expect("visitor interface must be emitted");
    assert!(visitor.content.contains("public interface Callback"));
    assert!(visitor.content.contains("FlowDecision inspect"));
    assert!(visitor.content.contains("return new FlowDecision.Proceed();"));

    let result = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("FlowDecision.java"))
        .expect("visitor result enum must be emitted");
    assert!(result.content.contains("public sealed interface FlowDecision"));
    assert!(result.content.contains("record Proceed()"));
    assert!(result.content.contains("record ReplaceWith(String value)"));

    let options = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("WorkConfig.java"))
        .expect("options record must be emitted");
    assert!(options.content.contains("@JsonIgnore Callback hook"));
    assert!(options.content.contains("withHook(final Callback value)"));
    assert!(!options.content.contains("Visitor hook"));
}
