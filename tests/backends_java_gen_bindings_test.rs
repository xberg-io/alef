use alef::backends::java::JavaBackend;
use alef::core::backend::Backend;
use alef::core::config::{NewAlefConfig, ResolvedCrateConfig};
use alef::core::ir::{
    ApiSurface, EnumDef, EnumVariant, ErrorDef, ErrorVariant, FieldDef, FunctionDef, MethodDef, ParamDef,
    PrimitiveType, ReceiverKind, TypeDef, TypeRef,
};

fn resolved_one(toml: &str) -> ResolvedCrateConfig {
    let cfg: NewAlefConfig = toml::from_str(toml).unwrap();
    cfg.resolve().unwrap().remove(0)
}

fn make_test_config(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"
"#
    ))
}

fn make_test_config_with_builder_always(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"

[crates.java.dto]
builder = "always"
"#
    ))
}

fn make_test_config_with_trait_bridge(package: &str) -> ResolvedCrateConfig {
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"

[crates.java]
package = "{package}"

[[crates.trait_bridges]]
trait_name = "Renderer"
register_fn = "register_renderer"
"#
    ))
}

fn make_newtype_field(ty: TypeRef) -> FieldDef {
    FieldDef {
        version: Default::default(),
        name: "0".to_string(),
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
    }
}

#[test]
fn trait_bridge_string_return_is_not_json_quoted() {
    let renderer = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "test_lib::Renderer".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "render".to_string(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: Some("TestError".to_string()),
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
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![renderer],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config_with_trait_bridge("com.example"))
        .unwrap();
    let bridge = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("RendererBridge.java"))
        .expect("RendererBridge.java")
        .content
        .as_str();

    assert!(
        bridge.contains("MemorySegment jsonCs = arena.allocateFrom(callbackResult);"),
        "Java trait callback string returns must pass raw UTF-8 through: {bridge}"
    );
    assert!(
        !bridge.contains("String json = JSON.writeValueAsString(callbackResult);"),
        "Java trait callback string returns must not be JSON-quoted: {bridge}"
    );
}

#[test]
fn trait_bridge_register_downcall_passes_vtable_address() {
    let renderer = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "test_lib::Renderer".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "render".to_string(),
            params: vec![],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: Some("TestError".to_string()),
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
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![renderer],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config_with_trait_bridge("com.example"))
        .unwrap();
    let native_lib = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("NativeLib.java"))
        .expect("NativeLib.java")
        .content
        .as_str();
    let bridge = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("RendererBridge.java"))
        .expect("RendererBridge.java")
        .content
        .as_str();

    assert!(
        !native_lib.contains("import java.lang.foreign.MemoryLayout;"),
        "NativeLib must not import MemoryLayout for pointer-based vtable registration, got:\n{native_lib}"
    );
    assert!(
        native_lib.contains("FunctionDescriptor.of(ValueLayout.JAVA_LONG,\n            ValueLayout.ADDRESS"),
        "register downcall must pass the vtable as an address, got:\n{native_lib}"
    );
    assert!(
        bridge.contains(
            "NativeLib.TEST_REGISTER_RENDERER.invoke(nameCs, bridge.vtableSegment(), MemorySegment.NULL, outErr)"
        ),
        "register helper should pass the vtable MemorySegment value, got:\n{bridge}"
    );
}

#[test]
fn bool_function_uses_widened_long_ffi_layout_and_boolean_wrapper_result() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "is_ready".to_string(),
            rust_path: "test_lib::is_ready".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "enabled".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::Bool),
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
            }],
            return_type: TypeRef::Primitive(PrimitiveType::Bool),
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
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config("com.example"))
        .unwrap();
    let native_lib = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("NativeLib.java"))
        .expect("NativeLib.java")
        .content
        .as_str();
    let main_class = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("TestLibRs.java"))
        .expect("TestLibRs.java")
        .content
        .as_str();

    assert!(
        native_lib.contains("FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.JAVA_LONG)"),
        "bool FFI params and returns must use the widened JAVA_LONG layout, got:\n{native_lib}"
    );
    assert!(!native_lib.contains("ValueLayout.JAVA_BOOLEAN"));
    assert!(
        main_class.contains("var primitiveResult = (int)(long) NativeLib.TEST_IS_READY.invoke((enabled ? 1 : 0));"),
        "wrapper must unbox the bool result as long and narrow it to int before the != 0 test, \
         because the native side returns int32_t under the widened JAVA_LONG layout, got:\n{main_class}"
    );
    assert!(
        main_class.contains("return primitiveResult != 0;"),
        "safe wrapper must convert the narrowed bool result to boolean, got:\n{main_class}"
    );
}

#[test]
fn string_return_uses_len_companion_and_bounded_decode() {
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "describe".to_string(),
            rust_path: "test_lib::describe".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "topic".to_string(),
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
            }],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("TestError".to_string()),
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
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config("com.example"))
        .unwrap();
    let native_lib = files
        .iter()
        .find(|f| f.path.ends_with("NativeLib.java"))
        .expect("NativeLib.java")
        .content
        .as_str();
    let main = files
        .iter()
        .find(|f| f.content.contains("long resultLen = (long)"))
        .expect("Java FFI facade with bounded string decode")
        .content
        .as_str();

    assert!(
        native_lib.contains("TEST_DESCRIBE_LEN"),
        "NativeLib must bind the _len companion: {native_lib}"
    );
    assert!(
        main.contains("long resultLen = (long) NativeLib.TEST_DESCRIBE_LEN.invoke(ctopic);"),
        "Java wrapper must call _len with the same args: {main}"
    );
    assert!(
        main.contains("String str = readCString(resultPtr, resultLen);"),
        "Java wrapper must decode through bounded helper: {main}"
    );
    assert!(
        main.contains("return ptr.reinterpret(byteLen + 1).getString(0);"),
        "readCString must bound the segment before decoding: {main}"
    );
    assert!(
        !main.contains("resultPtr.reinterpret(Long.MAX_VALUE).getString(0)"),
        "string return path must not decode with Long.MAX_VALUE: {main}"
    );
}

#[test]
fn named_param_from_json_is_checked_before_primary_call() {
    let config_type = TypeDef {
        name: "Config".to_string(),
        rust_path: "test_lib::Config".to_string(),
        original_rust_path: String::new(),
        fields: vec![FieldDef {
            version: Default::default(),
            name: "name".to_string(),
            ty: TypeRef::String,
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
        }],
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
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![config_type],
        functions: vec![FunctionDef {
            name: "configure".to_string(),
            rust_path: "test_lib::configure".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "config".to_string(),
                ty: TypeRef::Named("Config".to_string()),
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
            }],
            return_type: TypeRef::Unit,
            original_return_type: None,
            is_async: false,
            error_type: Some("TestError".to_string()),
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
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config("com.example"))
        .unwrap();
    let main = files
        .iter()
        .find(|f| f.content.contains("NativeLib.TEST_CONFIGURE.invoke"))
        .expect("Java FFI facade with configure")
        .content
        .as_str();
    let check_pos = main
        .find("if (cconfigJson != null && cconfig.equals(MemorySegment.NULL))")
        .unwrap();
    let call_pos = main.find("NativeLib.TEST_CONFIGURE.invoke(cconfig)").unwrap();

    assert!(
        check_pos < call_pos,
        "_from_json failure must be checked before primary call: {main}"
    );
    assert!(
        main[check_pos..call_pos].contains("checkLastError();"),
        "_from_json null check must preserve and throw the real last_error: {main}"
    );
}

#[test]
fn test_basic_generation() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test_lib::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![FieldDef {
                version: Default::default(),
                name: "timeout".to_string(),
                ty: TypeRef::Primitive(PrimitiveType::U32),
                optional: false,
                default: None,
                doc: "Timeout in seconds".to_string(),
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
        functions: vec![FunctionDef {
            name: "extract".to_string(),
            rust_path: "test_lib::extract".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "path".to_string(),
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
            }],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("Error".to_string()),
            doc: "Extract text".to_string(),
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
            name: "Mode".to_string(),
            rust_path: "test_lib::Mode".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Fast".to_string(),
                    fields: vec![],
                    doc: "Fast mode".to_string(),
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
                    serde_untagged: false,
                    name: "Accurate".to_string(),
                    fields: vec![],
                    doc: "Accurate mode".to_string(),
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
            doc: "Processing mode".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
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
"#,
    );

    let result = backend.generate_bindings(&api, &config);

    assert!(result.is_ok());
    let files = result.unwrap();

    assert!(files.len() >= 4, "expected at least 4 files, got {}", files.len());

    let native_lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("NativeLib"))
        .unwrap();
    assert!(native_lib.content.contains("class NativeLib"));
    assert!(native_lib.content.contains("TEST_EXTRACT"));
    assert!(native_lib.content.contains("MethodHandle"));

    let main_class = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TestLibRs.java"))
        .unwrap();
    assert!(main_class.content.contains("public final class TestLibRs"));
    assert!(main_class.content.contains("public static String extract"));
    assert!(main_class.content.contains("throws TestLibRsException"));

    let exception = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Exception"))
        .unwrap();
    assert!(
        exception
            .content
            .contains("public class TestLibRsException extends Exception")
    );
    assert!(exception.content.contains("private int code"));

    let enum_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Mode"))
        .unwrap();
    assert!(enum_file.content.contains("public enum Mode"));
    assert!(enum_file.content.contains("Fast"));
    assert!(enum_file.content.contains("Accurate"));
}

#[test]
fn test_ffi_excluded_types_are_not_generated_for_panama() {
    let backend = JavaBackend;
    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "test"
exclude_types = ["HiddenHandle"]

[crates.java]
package = "dev.example"
"#,
    );
    let hidden_type = TypeDef {
        name: "HiddenHandle".to_string(),
        rust_path: "test_lib::HiddenHandle".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![],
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
        doc: "Hidden FFI handle.".to_string(),
        cfg: None,
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_variant_wrapper: false,
        has_lifetime_params: false,
        has_private_fields: false,
        private_fields: Vec::new(),
        version: Default::default(),
    };
    let visible_type = TypeDef {
        name: "VisibleHandle".to_string(),
        rust_path: "test_lib::VisibleHandle".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![MethodDef {
            name: "hidden".to_string(),
            params: vec![],
            return_type: TypeRef::Named("HiddenHandle".to_string()),
            original_return_type: None,
            is_async: false,
            is_static: false,
            error_type: None,
            doc: "Returns the hidden handle.".to_string(),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            sanitized: false,
            returns_ref: false,
            returns_cow: false,
            return_newtype_wrapper: None,
            has_default_impl: false,
            trait_source: None,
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
        doc: "Visible FFI handle.".to_string(),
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
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![hidden_type, visible_type],
        functions: vec![FunctionDef {
            name: "hidden_handle".to_string(),
            rust_path: "test_lib::hidden_handle".to_string(),
            original_rust_path: String::new(),
            params: vec![],
            return_type: TypeRef::Named("HiddenHandle".to_string()),
            original_return_type: None,
            is_async: false,
            error_type: None,
            doc: "Returns the hidden handle.".to_string(),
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

    let files = backend.generate_bindings(&api, &config).unwrap();

    assert!(!files.iter().any(|file| file.path.ends_with("HiddenHandle.java")));
    assert!(files.iter().any(|file| file.path.ends_with("VisibleHandle.java")));
    for file in &files {
        assert!(!file.content.contains("TEST_HIDDEN_HANDLE"));
        assert!(!file.content.contains("TEST_VISIBLE_HANDLE_HIDDEN"));
    }
}

#[test]
fn test_duplicate_error_variant_exception_classes_are_emitted_once() {
    let backend = JavaBackend;
    let config = make_test_config("dev.example");
    let duplicate_variant = ErrorVariant {
        name: "DepthLimitExceeded".to_string(),
        error_code: None,
        message_template: Some("depth limit exceeded".to_string()),
        fields: vec![],
        has_source: false,
        has_from: false,
        is_unit: true,
        is_tuple: false,
        doc: "Depth limit exceeded.".to_string(),
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![],
        errors: vec![
            ErrorDef {
                exception_base: None,
                name: "GraphQLError".to_string(),
                rust_path: "test_lib::GraphQLError".to_string(),
                original_rust_path: String::new(),
                variants: vec![duplicate_variant.clone()],
                doc: "GraphQL errors.".to_string(),
                methods: vec![],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
            ErrorDef {
                exception_base: None,
                name: "SchemaError".to_string(),
                rust_path: "test_lib::SchemaError".to_string(),
                original_rust_path: String::new(),
                variants: vec![duplicate_variant],
                doc: "Schema errors.".to_string(),
                methods: vec![],
                binding_excluded: false,
                binding_exclusion_reason: None,
                version: Default::default(),
            },
        ],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &config).unwrap();
    let duplicate_count = files
        .iter()
        .filter(|file| file.path.ends_with("DepthLimitExceededException.java"))
        .count();

    assert_eq!(duplicate_count, 1);
}

#[test]
fn test_capabilities() {
    let backend = JavaBackend;
    let caps = backend.capabilities();

    assert!(caps.supports_async);
    assert!(caps.supports_classes);
    assert!(caps.supports_enums);
    assert!(caps.supports_option);
    assert!(caps.supports_result);
    assert!(!caps.supports_callbacks);
    assert!(!caps.supports_streaming);
}

#[test]
fn test_package_default_when_unconfigured() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "my_lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![],
        functions: vec![],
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
languages = ["java"]

[[crates]]
name = "my_lib"
sources = ["src/lib.rs"]
"#,
    );

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());

    let files = result.unwrap();
    let native_lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("NativeLib"))
        .unwrap();

    assert!(native_lib.content.contains("package unconfigured.alef"));
}

#[test]
fn test_optional_field_defaults_in_builder() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ConfigWithDefaults".to_string(),
            rust_path: "test_lib::ConfigWithDefaults".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                FieldDef {
                    version: Default::default(),
                    name: "list_indent_width".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::I64))),
                    optional: true,
                    default: Some("0".to_string()),
                    doc: "Optional list indent".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "bullets".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::String)),
                    optional: true,
                    default: Some("\"*\"".to_string()),
                    doc: "Optional bullets".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "escape_asterisks".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::Bool))),
                    optional: true,
                    default: Some("true".to_string()),
                    doc: "Optional escape flag".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "timeout_ms".to_string(),
                    ty: TypeRef::Optional(Box::new(TypeRef::Primitive(PrimitiveType::U64))),
                    optional: true,
                    default: None,
                    doc: "Optional timeout without default".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "field5".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Bool),
                    optional: false,
                    default: Some("false".to_string()),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "field6".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I32),
                    optional: false,
                    default: Some("0".to_string()),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "field7".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: Some("\"\"".to_string()),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "field8".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::F64),
                    optional: false,
                    default: Some("0.0".to_string()),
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
                },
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
            doc: "Config with defaults".to_string(),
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
"#,
    );

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();

    assert!(
        !files
            .iter()
            .any(|f| f.path.to_string_lossy().contains("ConfigWithDefaultsBuilder")),
        "No standalone *Builder.java file should be generated; builder is nested inside the record"
    );

    let record_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("ConfigWithDefaults.java"))
        .expect("Record file ConfigWithDefaults.java should be generated");

    let content = &record_file.content;

    assert!(
        content.contains("public static final class Builder"),
        "Record should contain nested 'public static final class Builder', got:\n{}",
        content
    );

    assert!(
        content.contains("@JsonDeserialize(builder = ConfigWithDefaults.Builder.class)"),
        "@JsonDeserialize should reference ConfigWithDefaults.Builder.class, got:\n{}",
        content
    );

    assert!(
        content.contains("public static Builder builder()"),
        "factory method should return Builder, got:\n{}",
        content
    );

    assert!(
        content.contains("Optional<Long> listIndentWidth = Optional.of(0L)"),
        "Optional Long field with default should use Optional.of(0L), got:\n{}",
        content
    );

    assert!(
        content.contains("Optional<String> bullets = Optional.of(\"*\")"),
        "Optional String field with default should use Optional.of(\"*\"), got:\n{}",
        content
    );

    assert!(
        content.contains("Optional<Boolean> escapeAsterisks = Optional.of(true)"),
        "Optional Boolean field with default should use Optional.of(true), got:\n{}",
        content
    );

    assert!(
        content.contains("Optional<Long> timeoutMs = Optional.empty()"),
        "Optional field without default should use Optional.empty(), got:\n{}",
        content
    );

    assert!(
        !content.contains("Optional<Long> listIndentWidth = 0;"),
        "Should not have raw value in Optional field"
    );
    assert!(
        !content.contains("Optional<String> bullets = \"\";"),
        "Should not have raw value in Optional field"
    );
    assert!(
        !content.contains("Optional<Boolean> escapeAsterisks = false;"),
        "Should not have raw value in Optional field"
    );
}

/// Regression: builder is inlined as a nested class — no `*Builder.java` file should be emitted.
#[test]
fn test_no_standalone_builder_java_file_emitted() {
    let backend = JavaBackend;

    let mut fields = vec![];
    for i in 1..=8 {
        fields.push(FieldDef {
            version: Default::default(),
            name: format!("field{}", i),
            ty: TypeRef::Primitive(PrimitiveType::Bool),
            optional: false,
            default: Some("true".to_string()),
            doc: String::new(),
            sanitized: false,
            is_boxed: false,
            type_rust_path: None,
            cfg: None,
            typed_default: Some(alef::core::ir::DefaultValue::BoolLiteral(true)),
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
        });
    }

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "MyOptions".to_string(),
            rust_path: "test_lib::MyOptions".to_string(),
            original_rust_path: String::new(),
            fields,
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: true,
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
    let files = backend.generate_bindings(&api, &config).unwrap();

    assert!(
        !files
            .iter()
            .any(|f| f.path.to_string_lossy().contains("MyOptionsBuilder")),
        "No standalone MyOptionsBuilder.java should be emitted; builder is nested inside MyOptions.java"
    );

    let record = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("MyOptions.java"))
        .expect("MyOptions.java must be generated");

    assert!(
        record.content.contains("public static final class Builder"),
        "MyOptions.java must contain nested Builder class"
    );
    assert!(
        record
            .content
            .contains("@JsonDeserialize(builder = MyOptions.Builder.class)"),
        "@JsonDeserialize must reference MyOptions.Builder.class"
    );
    assert!(
        record.content.contains("public static Builder builder()"),
        "factory must return Builder (not MyOptionsBuilder)"
    );
    assert!(
        record.content.contains("@JsonPOJOBuilder(withPrefix = \"with\""),
        "nested Builder must carry @JsonPOJOBuilder"
    );
}

/// Regression: a non-optional `#[serde(default)]` boolean field defaulting to `true` must restore
/// that default in the record's compact constructor. Boxed `@Nullable Boolean` fields arrive as
/// `null` when JSON omits them, so without the null-check the accessor returns `null` instead of
/// `true` (mirrors the boxed-numeric default handling). Primitive bool fields stay skipped.
#[test]
fn test_serde_default_boxed_boolean_true_restored_in_compact_ctor() {
    let backend = JavaBackend;

    let fields = vec![FieldDef {
        version: Default::default(),
        name: "deny_private".to_string(),
        ty: TypeRef::Primitive(PrimitiveType::Bool),
        optional: false,
        default: Some("/* serde(default) */".to_string()),
        doc: String::new(),
        sanitized: false,
        is_boxed: true,
        type_rust_path: None,
        cfg: None,
        typed_default: Some(alef::core::ir::DefaultValue::BoolLiteral(true)),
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
    }];

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "SsrfPolicy".to_string(),
            rust_path: "test_lib::SsrfPolicy".to_string(),
            original_rust_path: String::new(),
            fields,
            methods: vec![],
            is_opaque: false,
            is_clone: true,
            is_copy: false,
            is_trait: false,
            has_default: true,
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
    let files = backend.generate_bindings(&api, &config).unwrap();
    let record = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("SsrfPolicy.java"))
        .expect("SsrfPolicy.java must be generated");

    assert!(
        record
            .content
            .contains("if (denyPrivate == null) { denyPrivate = true; }"),
        "compact constructor must restore the serde-default `true` for boxed Boolean fields, got:\n{}",
        record.content
    );
}

#[test]
fn test_tagged_union_newtype_variants_produce_valid_java() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Message".to_string(),
            rust_path: "test_lib::Message".to_string(),
            original_rust_path: String::new(),
            serde_tag: Some("role".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: Some("snake_case".to_string()),
            rename_all_fields: None,
            methods: vec![],
            doc: String::new(),
            cfg: None,
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "System".to_string(),
                    fields: vec![make_newtype_field(TypeRef::Named("SystemMessage".to_string()))],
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
                    serde_untagged: false,
                    name: "User".to_string(),
                    fields: vec![make_newtype_field(TypeRef::Named("UserMessage".to_string()))],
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
                    serde_untagged: false,
                    name: "Assistant".to_string(),
                    fields: vec![make_newtype_field(TypeRef::Named("AssistantMessage".to_string()))],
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
            is_copy: false,
            has_serde: false,
            has_default: false,
            binding_excluded: false,
            binding_exclusion_reason: None,
            excluded_variants: vec![],
            version: Default::default(),
            ..Default::default()
        }],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "Error".to_string(),
            rust_path: "test_lib::Error".to_string(),
            original_rust_path: String::new(),
            variants: vec![],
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

    let files = backend
        .generate_bindings(&api, &make_test_config("dev.example"))
        .expect("generation should succeed");

    let message_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Message.java"))
        .expect("Message.java should be generated");

    let content = &message_file.content;

    assert!(
        content.contains("public sealed interface Message"),
        "should be sealed interface:\n{content}"
    );

    assert!(
        content.contains("@JsonDeserialize(using = MessageDeserializer.class)"),
        "should wire MessageDeserializer via @JsonDeserialize:\n{content}"
    );
    assert!(
        content.contains("class MessageDeserializer extends StdDeserializer<Message>"),
        "should emit a custom StdDeserializer for the sealed interface:\n{content}"
    );
    assert!(
        content.contains("node.get(\"role\")"),
        "deserializer should read the `role` discriminator:\n{content}"
    );
    assert!(
        content.contains("node.remove(\"role\")"),
        "deserializer should strip the tag before delegating to the variant type:\n{content}"
    );
    assert!(
        !content.contains("\"0\""),
        "numeric tuple index must not appear as a Java field name or @JsonProperty value:\n{content}"
    );
    assert!(
        !content.contains(" 0)"),
        "numeric field name \"0\" must not appear as Java identifier:\n{content}"
    );

    assert!(
        content.contains("SystemMessage value"),
        "System variant should have `value` field:\n{content}"
    );
    assert!(
        content.contains("UserMessage value"),
        "User variant should have `value` field:\n{content}"
    );
    assert!(
        content.contains("AssistantMessage value"),
        "Assistant variant should have `value` field:\n{content}"
    );
}

#[test]
fn test_output_path_no_doubling() {
    use std::path::PathBuf;

    let package = "dev.sample_crate";
    let package_path = package.replace('.', "/");

    let output_dir_1 = "packages/java/src/main/java/dev/sample_crate/";
    let base_path_1 = if output_dir_1.ends_with(&package_path) || output_dir_1.ends_with(&format!("{}/", package_path))
    {
        PathBuf::from(&output_dir_1)
    } else {
        PathBuf::from(&output_dir_1).join(&package_path)
    };
    assert_eq!(
        base_path_1,
        PathBuf::from("packages/java/src/main/java/dev/sample_crate/"),
        "Should not double the package path"
    );

    let output_dir_2 = "packages/java/src/main/java/";
    let base_path_2 = if output_dir_2.ends_with(&package_path) || output_dir_2.ends_with(&format!("{}/", package_path))
    {
        PathBuf::from(&output_dir_2)
    } else {
        PathBuf::from(&output_dir_2).join(&package_path)
    };
    assert_eq!(
        base_path_2,
        PathBuf::from("packages/java/src/main/java/dev/sample_crate"),
        "Should append package path when not already present"
    );
}

/// Streaming-adapter emission: when a `[[crates.adapters]]` entry has pattern = "streaming" and
/// owner_type = an opaque handle, the Java backend must emit (a) the three FFI iterator-handle
/// MethodHandles in NativeLib and (b) a public `chatStream(req)` instance method on the opaque
/// handle that returns `Stream<ChatCompletionChunk>` driven by those handles.
#[test]
fn test_streaming_adapter_emits_stream_method_on_opaque_handle() {
    use alef::core::ir::{MethodDef, ReceiverKind};

    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "tl"

[crates.java]
package = "com.example.test"

[[crates.adapters]]
name = "chat_stream"
pattern = "streaming"
core_path = "chat_stream"
owner_type = "DefaultClient"
item_type = "ChatCompletionChunk"
error_type = "TestError"
request_type = "test_lib::ChatCompletionRequest"

[[crates.adapters.params]]
name = "req"
type = "ChatCompletionRequest"
"#,
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "DefaultClient".to_string(),
                rust_path: "test_lib::DefaultClient".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "chat_stream".to_string(),
                    params: vec![],
                    return_type: TypeRef::Unit,
                    original_return_type: None,
                    is_async: true,
                    is_static: false,
                    error_type: Some("TestError".to_string()),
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
                name: "ChatCompletionRequest".to_string(),
                rust_path: "test_lib::ChatCompletionRequest".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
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
            TypeDef {
                name: "ChatCompletionChunk".to_string(),
                rust_path: "test_lib::ChatCompletionChunk".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
                has_stripped_cfg_fields: false,
                is_return_type: true,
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

    let backend = JavaBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let native_lib = files
        .iter()
        .find(|f| f.path.ends_with("NativeLib.java"))
        .expect("NativeLib.java must be generated");
    for needle in [
        "TL_DEFAULT_CLIENT_CHAT_STREAM_START",
        "tl_default_client_chat_stream_start",
        "TL_DEFAULT_CLIENT_CHAT_STREAM_NEXT",
        "tl_default_client_chat_stream_next",
        "TL_DEFAULT_CLIENT_CHAT_STREAM_FREE",
        "tl_default_client_chat_stream_free",
        "TL_CHAT_COMPLETION_REQUEST_FROM_JSON",
        "TL_CHAT_COMPLETION_CHUNK_TO_JSON",
    ] {
        assert!(
            native_lib.content.contains(needle),
            "NativeLib must contain `{needle}`. Got:\n{}",
            &native_lib.content[..native_lib.content.len().min(2000)]
        );
    }

    let client = files
        .iter()
        .find(|f| f.path.ends_with("DefaultClient.java"))
        .expect("DefaultClient.java must be generated");
    assert!(
        client
            .content
            .contains("public java.util.stream.Stream<ChatCompletionChunk> chatStream(final ChatCompletionRequest"),
        "DefaultClient must emit `chatStream` returning Stream<ChatCompletionChunk>. Got:\n{}",
        client.content
    );
    assert!(
        !client.content.contains("public Iterator<ChatCompletionChunk>"),
        "DefaultClient must NOT use bare Iterator<> return type for streaming methods"
    );
    assert!(
        !client.content.contains("import java.util.stream.Stream;"),
        "DefaultClient must NOT import java.util.stream.Stream (template uses FQN; bare import triggers Checkstyle UnusedImports). Got:\n{}",
        client.content
    );
    assert!(
        client.content.contains("java.util.stream.StreamSupport.stream("),
        "DefaultClient must bridge via fully-qualified java.util.stream.StreamSupport.stream(...). Got:\n{}",
        client.content
    );
    for needle in [
        "TL_DEFAULT_CLIENT_CHAT_STREAM_START.invoke",
        "TL_DEFAULT_CLIENT_CHAT_STREAM_NEXT.invoke",
        "TL_DEFAULT_CLIENT_CHAT_STREAM_FREE.invoke",
        "TL_CHAT_COMPLETION_CHUNK_TO_JSON.invoke",
        "TL_CHAT_COMPLETION_CHUNK_FREE.invoke",
    ] {
        assert!(
            client.content.contains(needle),
            "DefaultClient body must invoke `{needle}`"
        );
    }
}

#[test]
fn test_bytes_parameter_expansion_in_ffi_descriptor_and_invoke() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "process".to_string(),
            rust_path: "test_lib::process".to_string(),
            original_rust_path: String::new(),
            params: vec![
                ParamDef {
                    name: "content".to_string(),
                    ty: TypeRef::Bytes,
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
                    name: "file_type".to_string(),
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
            ],
            return_type: TypeRef::Primitive(PrimitiveType::I32),
            original_return_type: None,
            is_async: false,
            error_type: Some("Error".to_string()),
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
package = "com.test"
"#,
    );

    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();

    let native_lib = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("NativeLib"))
        .unwrap();

    assert!(
        native_lib.content.contains("FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ValueLayout.JAVA_LONG, ValueLayout.ADDRESS)"),
        "FunctionDescriptor must have 4 params: long return, ptr, len, string ptr. Got:\n{}",
        native_lib.content
    );

    let main_class = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TestLibRs.java"))
        .unwrap();

    assert!(
        main_class.content.contains(".invoke(ccontent, ccontentLen, cfileType"),
        "invoke() call must pass (ptr, len, string) for bytes parameter. Got:\n{}",
        main_class.content
    );
}

#[test]
fn test_dto_emits_as_record_with_fields_only() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "SimpleDto".to_string(),
            rust_path: "test_lib::SimpleDto".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                FieldDef {
                    version: Default::default(),
                    name: "name".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    doc: "Name field".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "count".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I32),
                    optional: false,
                    default: None,
                    doc: "Count field".to_string(),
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
                },
            ],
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
            doc: "A simple DTO".to_string(),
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

    let config = make_test_config("com.test");
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();

    let dto_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("SimpleDto.java"))
        .expect("SimpleDto.java should be generated");

    assert!(
        dto_file.content.contains("public record SimpleDto("),
        "Fields-only DTO should be emitted as record, not sealed class. Got:\n{}",
        dto_file.content
    );

    assert!(
        dto_file.content.contains("String name") && dto_file.content.contains("int count"),
        "Record should contain field parameters. Got:\n{}",
        dto_file.content
    );
}

/// Regression for issue #146: an instance method on an opaque handle that returns another opaque
/// handle must NOT free the returned pointer. The new wrapper owns the handle and frees it in
/// close(); freeing it in the accessor returns a wrapper around an already-freed handle
/// (use-after-free → native access-violation crash on the next call).
#[test]
fn test_opaque_handle_returning_method_does_not_free_result() {
    let backend = JavaBackend;

    let tree = TypeDef {
        name: "Tree".to_string(),
        rust_path: "test_lib::Tree".to_string(),
        is_opaque: true,
        doc: "A parsed tree".to_string(),
        methods: vec![MethodDef {
            name: "walk".to_string(),
            params: vec![],
            return_type: TypeRef::Named("TreeCursor".to_string()),
            receiver: Some(ReceiverKind::Ref),
            cfg: None,
            ..Default::default()
        }],
        ..Default::default()
    };
    let cursor = TypeDef {
        name: "TreeCursor".to_string(),
        rust_path: "test_lib::TreeCursor".to_string(),
        is_opaque: true,
        doc: "A cursor".to_string(),
        ..Default::default()
    };

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![tree, cursor],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_test_config("com.test");
    let files = backend.generate_bindings(&api, &config).expect("generate ok");

    let tree_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("Tree.java"))
        .expect("Tree.java should be generated");

    assert!(
        tree_file.content.contains("return new TreeCursor(resultPtr);"),
        "walk() should wrap the raw handle in a new TreeCursor. Got:\n{}",
        tree_file.content
    );
    assert!(
        !tree_file.content.contains("_FREE.invoke(resultPtr)"),
        "walk() must NOT free the returned handle (UAF, issue #146). Got:\n{}",
        tree_file.content
    );
}

#[test]
fn test_opaque_handle_type_remains_class() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "OpaqueHandle".to_string(),
            rust_path: "test_lib::OpaqueHandle".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![],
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
            doc: "An opaque FFI handle".to_string(),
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

    let config = make_test_config("com.test");
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();

    let handle_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("OpaqueHandle.java"))
        .expect("OpaqueHandle.java should be generated");

    assert!(
        handle_file.content.contains("public class OpaqueHandle")
            && handle_file.content.contains("implements AutoCloseable"),
        "Opaque handle type should be emitted as class implementing AutoCloseable. Got:\n{}",
        handle_file.content
    );
}

#[test]
fn test_sum_type_sealed_interface_with_record_variants() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "AuthConfig".to_string(),
            rust_path: "test_lib::AuthConfig".to_string(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Basic".to_string(),
                    fields: vec![
                        FieldDef {
                            version: Default::default(),
                            name: "username".to_string(),
                            ty: TypeRef::String,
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
                        },
                        FieldDef {
                            version: Default::default(),
                            name: "password".to_string(),
                            ty: TypeRef::String,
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
                        },
                    ],
                    doc: "Basic auth".to_string(),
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
                    serde_untagged: false,
                    name: "Bearer".to_string(),
                    fields: vec![FieldDef {
                        version: Default::default(),
                        name: "token".to_string(),
                        ty: TypeRef::String,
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
                    }],
                    doc: "Bearer token auth".to_string(),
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
            doc: "Authentication configuration".to_string(),
            cfg: None,
            is_copy: false,
            has_serde: false,
            has_default: false,
            serde_tag: Some("type".to_string()),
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

    let config = make_test_config("com.test");
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok());
    let files = result.unwrap();

    let enum_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("AuthConfig.java"))
        .expect("AuthConfig.java should be generated");

    assert!(
        enum_file.content.contains("public sealed interface AuthConfig"),
        "Sum type should emit as sealed interface. Got:\n{}",
        enum_file.content
    );

    assert!(
        enum_file.content.contains("record Basic(") || enum_file.content.contains("record Bearer("),
        "Sealed interface variants should be emitted as records. Got:\n{}",
        enum_file.content
    );
}

/// Regression: streaming method signature must use `Stream<T>`, never bare `Iterator<T>`.
#[test]
fn test_streaming_method_returns_stream_not_iterator() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "stream_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sl"

[crates.java]
package = "com.example.stream"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "EventSource"
item_type = "Event"
error_type = "StreamError"
request_type = "stream_lib::EventRequest"

[[crates.adapters.params]]
name = "req"
type = "EventRequest"
"#,
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "stream_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "EventSource".to_string(),
                rust_path: "stream_lib::EventSource".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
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
                name: "EventRequest".to_string(),
                rust_path: "stream_lib::EventRequest".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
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
            TypeDef {
                name: "Event".to_string(),
                rust_path: "stream_lib::Event".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
                has_stripped_cfg_fields: false,
                is_return_type: true,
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

    let backend = JavaBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let source = files
        .iter()
        .find(|f| f.path.ends_with("EventSource.java"))
        .expect("EventSource.java must be generated");

    assert!(
        source.content.contains("java.util.stream.Stream<"),
        "streaming method must return java.util.stream.Stream<T> (FQN). Got:\n{}",
        source.content
    );
    assert!(
        !source.content.contains("public Iterator<"),
        "streaming method must NOT return bare Iterator<T>. Got:\n{}",
        source.content
    );

    assert!(
        source.content.contains("java.util.stream.StreamSupport.stream("),
        "streaming bridge must use java.util.stream.StreamSupport.stream(). Got:\n{}",
        source.content
    );

    assert!(
        !source.content.contains("import java.util.stream.Stream;"),
        "must NOT import java.util.stream.Stream (template uses FQN). Got:\n{}",
        source.content
    );
}

/// Regression: tagged enum with data variants emits `sealed interface` with each
/// variant as a `record` implementing the sealed interface.
#[test]
fn test_tagged_enum_emits_sealed_interface_with_record_variants() {
    let backend = JavaBackend;

    let make_field = |name: &str, ty: TypeRef| FieldDef {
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

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "Shape".to_string(),
            rust_path: "test_lib::Shape".to_string(),
            original_rust_path: String::new(),
            serde_tag: Some("kind".to_string()),
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: None,
            rename_all_fields: None,
            methods: vec![],
            doc: "A geometric shape".to_string(),
            cfg: None,
            variants: vec![
                EnumVariant {
                    serde_untagged: false,
                    name: "Circle".to_string(),
                    fields: vec![make_field("radius", TypeRef::Primitive(PrimitiveType::F64))],
                    doc: "A circle".to_string(),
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
                    serde_untagged: false,
                    name: "Rectangle".to_string(),
                    fields: vec![
                        make_field("width", TypeRef::Primitive(PrimitiveType::F64)),
                        make_field("height", TypeRef::Primitive(PrimitiveType::F64)),
                    ],
                    doc: "A rectangle".to_string(),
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

    let files = backend
        .generate_bindings(&api, &make_test_config("com.example"))
        .expect("generation should succeed");

    let shape_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Shape.java"))
        .expect("Shape.java should be generated");

    let content = &shape_file.content;

    assert!(
        content.contains("public sealed interface Shape"),
        "tagged enum must emit as sealed interface. Got:\n{content}"
    );
    assert!(
        content.contains("Circle") && content.contains("Rectangle"),
        "sealed interface file must contain all variant names. Got:\n{content}"
    );

    assert!(
        content.contains("record Circle("),
        "Circle variant must be emitted as a record. Got:\n{content}"
    );
    assert!(
        content.contains("record Rectangle("),
        "Rectangle variant must be emitted as a record. Got:\n{content}"
    );
    assert!(
        content.contains("implements Shape"),
        "variant records must implement the sealed interface. Got:\n{content}"
    );
}

/// Regression: plain product DTOs (no tagged enum) emit as `public record`, not sealed class.
#[test]
fn test_plain_dto_emits_as_record_not_sealed_class() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "ModelInfo".to_string(),
            rust_path: "test_lib::ModelInfo".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                FieldDef {
                    version: Default::default(),
                    name: "id".to_string(),
                    ty: TypeRef::String,
                    optional: false,
                    default: None,
                    doc: "Model identifier".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "context_length".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I64),
                    optional: false,
                    default: None,
                    doc: "Max context length".to_string(),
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
                },
            ],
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
            doc: "LLM model metadata".to_string(),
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

    let files = backend
        .generate_bindings(&api, &make_test_config("com.example"))
        .expect("generation should succeed");

    let dto_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("ModelInfo.java"))
        .expect("ModelInfo.java should be generated");

    let content = &dto_file.content;

    assert!(
        content.contains("public record ModelInfo("),
        "plain product DTO must be a record. Got:\n{content}"
    );
    assert!(
        !content.contains("sealed interface"),
        "plain DTO must not emit as sealed interface. Got:\n{content}"
    );
}

#[test]
fn test_option_params_and_returns_emit_nullable_annotations() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "User".to_string(),
                rust_path: "test_lib::User".to_string(),
                original_rust_path: String::new(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "id".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U64),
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
                name: "Client".to_string(),
                rust_path: "test_lib::Client".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "display_name".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    cfg: None,
                    is_static: false,
                    params: vec![],
                    return_type: TypeRef::Optional(Box::new(TypeRef::String)),
                    original_return_type: None,
                    is_async: false,
                    doc: String::new(),
                    error_type: Some("Error".to_string()),
                    sanitized: false,
                    trait_source: None,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    has_default_impl: false,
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
        ],
        functions: vec![
            FunctionDef {
                name: "extract_file".to_string(),
                rust_path: "test_lib::extract_file".to_string(),
                original_rust_path: String::new(),
                params: vec![
                    ParamDef {
                        name: "path".to_string(),
                        ty: TypeRef::Path,
                        ..Default::default()
                    },
                    ParamDef {
                        name: "mime_type".to_string(),
                        ty: TypeRef::String,
                        optional: true,
                        ..Default::default()
                    },
                    ParamDef {
                        name: "max_pages".to_string(),
                        ty: TypeRef::Primitive(PrimitiveType::U32),
                        optional: true,
                        ..Default::default()
                    },
                ],
                return_type: TypeRef::String,
                original_return_type: None,
                is_async: false,
                error_type: Some("Error".to_string()),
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
            },
            FunctionDef {
                name: "find_user".to_string(),
                rust_path: "test_lib::find_user".to_string(),
                original_rust_path: String::new(),
                params: vec![ParamDef {
                    name: "id".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::U64),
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
                }],
                return_type: TypeRef::Optional(Box::new(TypeRef::Named("User".to_string()))),
                original_return_type: None,
                is_async: false,
                error_type: Some("Error".to_string()),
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
            },
        ],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let config = make_test_config("dev.test");
    let result = backend.generate_bindings(&api, &config);
    assert!(result.is_ok(), "generation failed: {:?}", result.err());

    let files = result.unwrap();

    let raw = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("TestLibRs.java"))
        .expect("TestLibRs.java should be generated");
    let content = &raw.content;
    let facade_files = backend
        .generate_public_api(&api, &config)
        .expect("public api generation");
    let facade = facade_files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("TestLib.java"))
        .expect("TestLib.java facade should be generated");

    assert!(
        facade.content.contains("final @Nullable Integer maxPages")
            && facade
                .content
                .contains("return TestLibRs.extractFile(path, mimeType, maxPages);"),
        "full overload must delegate an explicit optional u32 value, including zero. Got:\n{}",
        facade.content
    );
    assert!(
        facade
            .content
            .contains("return TestLibRs.extractFile(path, null, null);"),
        "short overload must preserve absent optional arguments. Got:\n{}",
        facade.content
    );
    assert!(
        content.contains("@Nullable String mimeType"),
        "Optional String parameter should be @Nullable. Got:\n{content}"
    );

    assert!(
        content.contains("final java.nio.file.Path path"),
        "Non-optional Path parameter should not be annotated. Got:\n{content}"
    );
    assert!(!content.contains("@Nullable java.nio.file.Path path"));

    assert!(
        content.contains("public static Optional<User> findUser(final long id)"),
        "Optional return type should be Optional<T>. Got:\n{content}"
    );

    let client = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("Client.java"))
        .expect("Client.java should be generated");
    assert!(
        client.content.contains("public Optional<String> displayName()"),
        "Optional method return type should be Optional<T>. Got:\n{}",
        client.content
    );
    assert!(client.content.contains("import java.util.Optional;"));

    assert!(content.contains("import org.jspecify.annotations.Nullable;"));
}

/// Regression: streaming method template uses fully-qualified `java.util.stream.Stream<T>` and
/// `java.util.stream.StreamSupport.stream(...)` in the method body, so adding `import
/// java.util.stream.Stream;` is redundant and triggers Checkstyle's `UnusedImports` rule. This
/// test asserts the import is absent for opaque-handle classes that own streaming adapters.
#[test]
fn test_no_stream_import_emitted_for_streaming_opaque_handle() {
    let config = resolved_one(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "stream_lib"
sources = ["src/lib.rs"]

[crates.ffi]
prefix = "sl"

[crates.java]
package = "com.example.streamfix"

[[crates.adapters]]
name = "events"
pattern = "streaming"
core_path = "events"
owner_type = "EventSource"
item_type = "Event"
error_type = "StreamError"
request_type = "stream_lib::EventRequest"

[[crates.adapters.params]]
name = "req"
type = "EventRequest"
"#,
    );

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "stream_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "EventSource".to_string(),
                rust_path: "stream_lib::EventSource".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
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
                name: "EventRequest".to_string(),
                rust_path: "stream_lib::EventRequest".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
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
            TypeDef {
                name: "Event".to_string(),
                rust_path: "stream_lib::Event".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: true,
                has_stripped_cfg_fields: false,
                is_return_type: true,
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

    let backend = JavaBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let source = files
        .iter()
        .find(|f| f.path.ends_with("EventSource.java"))
        .expect("EventSource.java must be generated");

    assert!(
        !source.content.contains("import java.util.stream.Stream;"),
        "EventSource.java must NOT import java.util.stream.Stream; \
         template uses FQN — bare import triggers Checkstyle UnusedImports. Got:\n{}",
        source.content
    );

    assert!(
        source.content.contains("java.util.stream.Stream<"),
        "Streaming method must use java.util.stream.Stream<T> FQN in signature. Got:\n{}",
        source.content
    );
    assert!(
        source.content.contains("java.util.stream.StreamSupport.stream("),
        "Streaming bridge must use java.util.stream.StreamSupport.stream() FQN. Got:\n{}",
        source.content
    );
}

#[test]
fn facade_unwraps_optional_string_return_via_or_else_null() {
    let backend = JavaBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "detect_language".to_string(),
            rust_path: "test_lib::detect_language".to_string(),
            original_rust_path: String::new(),
            params: vec![ParamDef {
                name: "path".to_string(),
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
            }],
            return_type: TypeRef::Optional(Box::new(TypeRef::String)),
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

    let config = make_test_config("dev.test");
    let files = backend
        .generate_public_api(&api, &config)
        .expect("public api generation");
    let facade = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("TestLib.java"))
        .expect("facade TestLib.java must be emitted by generate_public_api");
    let content = &facade.content;

    assert!(
        content.contains("public static @Nullable String detectLanguage"),
        "facade must declare @Nullable String detectLanguage, got:\n{content}"
    );
    assert!(
        content.contains(".detectLanguage(path).orElse(null);"),
        "facade must unwrap the bridge's Optional<String> via .orElse(null), got:\n{content}"
    );
}

#[test]
fn optional_named_method_body_wraps_via_optional_of() {
    let backend = JavaBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "DemoItem".to_string(),
                rust_path: "test_lib::DemoItem".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![],
                is_opaque: false,
                is_clone: true,
                is_copy: false,
                is_trait: false,
                has_default: false,
                has_stripped_cfg_fields: false,
                is_return_type: true,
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
            TypeDef {
                name: "DemoHandle".to_string(),
                rust_path: "test_lib::DemoHandle".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "maybe_item".to_string(),
                    receiver: Some(ReceiverKind::Ref),
                    cfg: None,
                    is_static: false,
                    params: vec![],
                    return_type: TypeRef::Optional(Box::new(TypeRef::Named("DemoItem".to_string()))),
                    original_return_type: None,
                    is_async: false,
                    doc: String::new(),
                    error_type: Some("Error".to_string()),
                    sanitized: false,
                    trait_source: None,
                    returns_ref: false,
                    returns_cow: false,
                    return_newtype_wrapper: None,
                    binding_excluded: false,
                    binding_exclusion_reason: None,
                    has_default_impl: false,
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

    let config = make_test_config("dev.test");
    let files = backend.generate_bindings(&api, &config).expect("generation");
    let handle = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("DemoHandle.java"))
        .expect("DemoHandle.java must be emitted");
    let content = &handle.content;

    assert!(
        content.contains("public Optional<DemoItem> maybeItem("),
        "maybeItem must declare Optional<DemoItem> return, got:\n{content}"
    );
    let has_wrapped_of = content
        .contains("return java.util.Optional.of(STREAM_MAPPER.readValue(json, DemoItem.class));")
        || content.contains("return Optional.of(STREAM_MAPPER.readValue(json, DemoItem.class));");
    assert!(
        has_wrapped_of,
        "Optional<DemoItem> body must wrap readValue in Optional.of(...), got:\n{content}"
    );
    assert!(
        content.contains("return java.util.Optional.empty();") || content.contains("return Optional.empty();"),
        "null-handle branch must return Optional.empty() (not bare null), got:\n{content}"
    );
    assert!(
        !content.contains("return STREAM_MAPPER.readValue(json, DemoItem.class);"),
        "Optional<DemoItem> body must not return a bare DemoItem, got:\n{content}"
    );
}

#[test]
fn builder_optional_fields_use_nullable_not_optional_in_setters() {
    let backend = JavaBackend;

    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Config".to_string(),
            rust_path: "test::Config".to_string(),
            original_rust_path: String::new(),
            fields: vec![
                FieldDef {
                    version: Default::default(),
                    name: "enabled".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::Bool),
                    optional: false,
                    default: Some("false".to_string()),
                    doc: "Enable feature".to_string(),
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
                },
                FieldDef {
                    version: Default::default(),
                    name: "description".to_string(),
                    ty: TypeRef::String,
                    optional: true,
                    default: None,
                    doc: "Optional description".to_string(),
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
                },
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
            doc: "Configuration object".to_string(),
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

    let config = make_test_config_with_builder_always("dev.test");
    let files = backend.generate_bindings(&api, &config).expect("generation");
    let config_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("Config.java"))
        .expect("Config.java must be emitted");
    let content = &config_file.content;

    assert!(
        content.contains("public Builder withDescription(final @Nullable String value)"),
        "Builder setter for optional String field must use @Nullable String, got:\n{content}"
    );
    assert!(
        !content.contains("public Builder withDescription(final Optional<String>"),
        "Builder setter must NOT use Optional<String> in signature, got:\n{content}"
    );
    assert!(
        content.contains("import org.jspecify.annotations.Nullable;"),
        "@Nullable must be imported, got:\n{content}"
    );
}

#[test]
fn json_util_centralizes_from_json_deserialization() {
    let backend = JavaBackend;

    let api = ApiSurface {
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

fn make_assistant_content_enum() -> alef::core::ir::EnumDef {
    alef::core::ir::EnumDef {
        is_non_exhaustive: false,
        name: "AssistantContent".to_string(),
        rust_path: "test_lib::AssistantContent".to_string(),
        original_rust_path: String::new(),
        methods: vec![],
        doc: "Multimodal assistant content.".to_string(),
        cfg: None,
        is_copy: false,
        has_serde: true,
        has_default: false,
        serde_tag: None,
        serde_content: None,
        serde_untagged: true,
        serde_rename_all: None,
        rename_all_fields: None,
        variants: vec![
            alef::core::ir::EnumVariant {
                serde_untagged: false,
                name: "Text".to_string(),
                doc: String::new(),
                fields: vec![make_newtype_field(TypeRef::String)],
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: true,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
            alef::core::ir::EnumVariant {
                serde_untagged: false,
                name: "Parts".to_string(),
                doc: String::new(),
                fields: vec![make_newtype_field(TypeRef::Vec(Box::new(TypeRef::Named(
                    "ContentPart".to_string(),
                ))))],
                is_default: false,
                serde_rename: None,
                binding_excluded: false,
                binding_exclusion_reason: None,
                is_tuple: true,
                sensitive: false,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            },
        ],
        binding_excluded: false,
        binding_exclusion_reason: None,
        excluded_variants: vec![],
        version: Default::default(),
        ..Default::default()
    }
}

fn resolved_with_text_types(text_types: &[&str]) -> ResolvedCrateConfig {
    let list = text_types
        .iter()
        .map(|s| format!("\"{s}\""))
        .collect::<Vec<_>>()
        .join(", ");
    resolved_one(&format!(
        r#"
[workspace]
languages = ["java", "ffi"]

[[crates]]
name = "test_lib"
sources = ["src/lib.rs"]
untagged_union_text_types = [{list}]

[crates.ffi]
prefix = "test"

[crates.java]
package = "dev.test"
"#
    ))
}

/// Without `untagged_union_text_types` configured, no `text()` method appears.
#[test]
fn java_untagged_wrapper_without_text_types_does_not_emit_text_method() {
    let backend = JavaBackend;
    let config = make_test_config("dev.test");

    let api = ApiSurface {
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

#[test]
fn trait_bridge_sync_infallible_primitive_uses_direct_value_convention() {
    let make_method = |name: &str, params: Vec<ParamDef>, ret: TypeRef| MethodDef {
        name: name.to_string(),
        params,
        return_type: ret,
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
    };
    let text_param = ParamDef {
        name: "text".to_string(),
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
    };
    let tokenizer = TypeDef {
        name: "Renderer".to_string(),
        rust_path: "test_lib::Renderer".to_string(),
        original_rust_path: String::new(),
        fields: vec![],
        methods: vec![
            make_method(
                "count_tokens",
                vec![text_param],
                TypeRef::Primitive(PrimitiveType::Usize),
            ),
            make_method("reset", vec![], TypeRef::Unit),
            make_method("cache_dir", vec![], TypeRef::Path),
            make_method("raw_state", vec![], TypeRef::Bytes),
        ],
        is_opaque: true,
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
    };
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![tokenizer],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: Default::default(),
        excluded_trait_names: Default::default(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = JavaBackend
        .generate_bindings(&api, &make_test_config_with_trait_bridge("com.example"))
        .unwrap();
    let bridge = files
        .iter()
        .find(|f| f.path.file_name().and_then(|n| n.to_str()) == Some("RendererBridge.java"))
        .expect("RendererBridge.java")
        .content
        .as_str();

    assert!(
        bridge.contains("MethodType.methodType(long.class, MemorySegment.class, MemorySegment.class)"),
        "direct-value stub must bind (userData, text) -> long: {bridge}"
    );
    assert!(
        bridge.contains("FunctionDescriptor.of(ValueLayout.JAVA_LONG, ValueLayout.ADDRESS, ValueLayout.ADDRESS)"),
        "direct-value descriptor must be JAVA_LONG(ADDRESS, ADDRESS): {bridge}"
    );
    assert!(
        bridge.contains("private long handleCountTokens(MemorySegment userData, MemorySegment text_in)"),
        "direct-value handler must return long with no out params: {bridge}"
    );
    assert!(
        bridge.contains("host 'count_tokens' threw") && bridge.contains("return 0L;"),
        "direct-value handler must log the host exception and return the default: {bridge}"
    );
    assert!(
        bridge.contains("FunctionDescriptor.ofVoid(ValueLayout.ADDRESS)"),
        "infallible unit stub must use ofVoid with only userData: {bridge}"
    );
    assert!(
        bridge.contains("private void handleReset(MemorySegment userData)"),
        "infallible unit handler must be void with no out params: {bridge}"
    );
    assert!(
        !bridge.contains("private int handleCountTokens"),
        "count_tokens must not use the int-status JSON convention: {bridge}"
    );
    assert!(
        bridge.contains("private int handleCacheDir(MemorySegment userData, MemorySegment outResult)"),
        "infallible Path handler must carry outResult only: {bridge}"
    );
    assert!(
        !bridge.contains("handleCacheDir(MemorySegment userData, MemorySegment outResult, MemorySegment outError)"),
        "infallible Path slot has no outError on the C ABI: {bridge}"
    );
    assert!(
        bridge.contains("host 'cache_dir' threw"),
        "infallible Path catch must log instead of writeError: {bridge}"
    );
    assert!(
        bridge.contains("private int handleRawState(MemorySegment userData)"),
        "infallible Bytes handler must carry no out-pointers: {bridge}"
    );
}

fn make_plain_enum_variant(name: &str, serde_rename: Option<&str>) -> EnumVariant {
    EnumVariant {
        serde_untagged: false,
        name: name.to_string(),
        fields: vec![],
        doc: String::new(),
        is_default: false,
        serde_rename: serde_rename.map(str::to_string),
        binding_excluded: false,
        binding_exclusion_reason: None,
        is_tuple: false,
        sensitive: false,
        originally_had_data_fields: false,
        cfg: None,
        version: Default::default(),
    }
}

fn generate_plain_enum_content(serde_rename_all: Option<&str>, serde_rename: Option<&str>) -> String {
    let backend = JavaBackend;
    let api = ApiSurface {
        unresolved_modules: Vec::new(),
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "NodeContent".to_string(),
            rust_path: "test_lib::NodeContent".to_string(),
            original_rust_path: String::new(),
            variants: vec![make_plain_enum_variant("ListItem", serde_rename)],
            methods: vec![],
            doc: String::new(),
            cfg: None,
            is_copy: false,
            has_serde: true,
            has_default: false,
            serde_tag: None,
            serde_content: None,
            serde_untagged: false,
            serde_rename_all: serde_rename_all.map(str::to_string),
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

    let files = backend
        .generate_bindings(&api, &make_test_config("dev.example"))
        .expect("generation should succeed");
    files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("NodeContent.java"))
        .expect("NodeContent.java should be generated")
        .content
        .clone()
}

/// Regression for the fallback wire-name bug: with no `#[serde(rename_all)]`/`rename`, serde emits
/// the variant name verbatim, not lowercased; an explicit `serde(rename)` must beat `rename_all`.
///
/// The Java constant identifier left of the parenthesis is SCREAMING_SNAKE (`LIST_ITEM`), Java's
/// own convention; the wire literal inside it is serde's and is what this test is really about.
/// Asserting the whole `CONSTANT("wire")` pair keeps the two visibly independent -- the casing of
/// one must never be allowed to drag the other with it, which is exactly the confusion that let
/// the generator emit a Rust-cased constant for as long as it did. ~keep
#[test]
fn plain_enum_json_name_matches_serde_wire_format() {
    let cases: &[(Option<&str>, Option<&str>, &str)] = &[
        (None, None, "LIST_ITEM(\"ListItem\")"),
        (Some("snake_case"), None, "LIST_ITEM(\"list_item\")"),
        (Some("camelCase"), None, "LIST_ITEM(\"listItem\")"),
        (Some("SCREAMING_SNAKE_CASE"), None, "LIST_ITEM(\"LIST_ITEM\")"),
        (Some("snake_case"), Some("li"), "LIST_ITEM(\"li\")"),
    ];

    for (rename_all, serde_rename, expected) in cases {
        let content = generate_plain_enum_content(*rename_all, *serde_rename);
        assert!(
            content.contains(expected),
            "rename_all={rename_all:?} serde_rename={serde_rename:?}: expected {expected:?} in generated enum, got:\n{content}"
        );
    }
}

/// Regression for the `super(message)` constructor mismatch: `error_gen/java_error_base.jinja`
/// generates `{{ base_name }}(final String message) { super(message); }` unconditionally, so the
/// root exception class `exception_class.jinja` emits (`{{ class_name }}Exception`, extended
/// directly by every error's base exception) must declare a matching single-`String` constructor.
/// It previously declared only `(int, String)` and `(String, Throwable)`, so every generated error
/// hierarchy failed `javac` with "no suitable constructor found" -- see GH error dispatch notes.
///
/// This asserts the RELATIONAL invariant rather than grepping for the new constructor's text: for
/// every generated class whose constructor body is exactly `super(<param>);` with a single String
/// parameter, the class it `extends` must itself declare a single-String constructor. A text grep
/// for `(final String message)` would pass even if the fix landed on the wrong class, or if a
/// future template introduced the same mismatch under a different class name. ~keep
#[test]
fn every_single_string_super_call_has_a_matching_parent_constructor() {
    let backend = JavaBackend;
    let config = make_test_config("dev.example");
    let api = ApiSurface {
        crate_name: "test_lib".to_string(),
        version: "0.1.0".to_string(),
        functions: vec![FunctionDef {
            name: "load".to_string(),
            rust_path: "test_lib::load".to_string(),
            error_type: Some("XbergError".to_string()),
            ..Default::default()
        }],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "XbergError".to_string(),
            rust_path: "test_lib::XbergError".to_string(),
            variants: vec![ErrorVariant {
                name: "LoadError".to_string(),
                error_code: None,
                message_template: Some("load failed".to_string()),
                fields: vec![],
                has_source: false,
                has_from: false,
                is_unit: true,
                is_tuple: false,
                doc: "Load error.".to_string(),
            }],
            original_rust_path: String::new(),
            doc: "Xberg errors.".to_string(),
            methods: vec![],
            binding_excluded: false,
            binding_exclusion_reason: None,
            version: Default::default(),
        }],
        ..Default::default()
    };

    let files = backend
        .generate_bindings(&api, &config)
        .expect("error hierarchy generation should succeed");

    let class_re = regex::Regex::new(r"class (\w+)(?: extends (\w+))?").unwrap();
    let ctor_re = regex::Regex::new(r"(\w+)\(final String (\w+)\)\s*\{\s*super\((\w+)\);").unwrap();
    let ctor_decl_re = |class: &str| regex::Regex::new(&format!(r"{class}\(final String \w+\)")).unwrap();

    let mut extends: std::collections::HashMap<String, Option<String>> = std::collections::HashMap::new();
    let mut content_by_class: std::collections::HashMap<String, String> = std::collections::HashMap::new();

    for file in &files {
        if let Some(caps) = class_re.captures(&file.content) {
            let class_name = caps[1].to_string();
            let parent = caps.get(2).map(|m| m.as_str().to_string());
            extends.insert(class_name.clone(), parent);
            content_by_class.insert(class_name, file.content.clone());
        }
    }

    let mut checked_single_string_super_calls = 0usize;
    for (class_name, content) in &content_by_class {
        for caps in ctor_re.captures_iter(content) {
            let ctor_owner = &caps[1];
            if ctor_owner != class_name {
                continue;
            }
            checked_single_string_super_calls += 1;

            let parent = extends.get(class_name).and_then(|p| p.as_ref()).unwrap_or_else(|| {
                panic!("{class_name} calls super(message) with one String arg but declares no parent class")
            });

            // A parent outside our generated set (e.g. `Exception` itself) is a JDK class whose
            // `(String)` constructor is a documented fact, not something this generator emits --
            // only generated parents are in scope for the relational check.
            let Some(parent_content) = content_by_class.get(parent) else {
                continue;
            };

            assert!(
                ctor_decl_re(parent).is_match(parent_content),
                "{class_name} calls a single-String super(...), but its parent {parent} declares no \
                 single-String constructor:\n{parent_content}"
            );
        }
    }

    assert!(
        checked_single_string_super_calls >= 2,
        "expected to find single-String super() calls in the generated error hierarchy (base \
         exception extending the root exception, and variant exception extending the base), \
         found {checked_single_string_super_calls}"
    );
}
