use super::*;

/// B6: Consecutive using directives must each be on their own line, not concatenated.
/// Regression test for issue where `using System.Runtime.InteropServices;using System.Text.Json;`
/// appeared on a single line instead of separate lines.
#[test]
fn test_using_directives_each_on_own_line() {
    let backend = CsharpBackend;
    let config = minimal_csharp_config("test");
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "Parser".to_string(),
            rust_path: "test::Parser".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "parse".to_string(),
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
    let files = backend.generate_bindings(&api, &config).unwrap();
    let parser_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("Parser.cs"))
        .expect("Parser.cs should be generated");

    let content = &parser_file.content;
    let using_section = content
        .lines()
        .take_while(|line| !line.contains("namespace"))
        .collect::<Vec<_>>()
        .join("\n");

    for line in using_section.lines() {
        let using_count = line.matches("using ").count();
        assert!(
            using_count <= 1,
            "Each line must contain at most one 'using' directive, but found {} in: {}",
            using_count,
            line
        );
    }
}

#[test]
fn test_client_constructors_emits_factory_method_and_pinvoke() {
    let toml_str = r#"
[workspace]
languages = ["csharp"]

[[crates]]
name = "my-lib"
sources = ["src/lib.rs"]

[crates.csharp]
namespace = "MyLib"

[workspace.client_constructors.DefaultClient]
body = "my_lib::DefaultClient::new(api_key)"
error_type = "String"

[[workspace.client_constructors.DefaultClient.params]]
name = "api_key"
type = "*const std::ffi::c_char"
"#;
    let cfg: NewAlefConfig = toml::from_str(toml_str).unwrap();
    let config = cfg.resolve().unwrap().remove(0);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".to_string(),
        version: "1.0.0".to_string(),
        types: vec![TypeDef {
            name: "DefaultClient".to_string(),
            rust_path: "my_lib::DefaultClient".to_string(),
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

    let backend = CsharpBackend;
    let files = backend.generate_bindings(&api, &config).unwrap();

    let handle_file = files.iter().find(|f| f.path.ends_with("DefaultClient.cs"));
    assert!(handle_file.is_some(), "DefaultClient.cs must be emitted");
    let handle_content = &handle_file.unwrap().content;

    assert!(
        handle_content.contains("public static DefaultClient Create("),
        "should emit public static Create factory: {handle_content}"
    );
    assert!(
        handle_content.contains("string apiKey"),
        "string param should appear as C# string in factory signature: {handle_content}"
    );
    assert!(
        handle_content.contains("NativeMethods.DefaultClientNew("),
        "factory should call NativeMethods.DefaultClientNew: {handle_content}"
    );

    let native_methods_file = files.iter().find(|f| f.path.ends_with("NativeMethods.cs"));
    assert!(native_methods_file.is_some(), "NativeMethods.cs must be emitted");
    let native_content = &native_methods_file.unwrap().content;

    assert!(
        native_content.contains("DefaultClientNew("),
        "NativeMethods should declare DefaultClientNew P/Invoke: {native_content}"
    );
    assert!(
        native_content.contains("[MarshalAs(UnmanagedType.LPUTF8Str)] string apiKey"),
        "string param should use explicit UTF-8 marshalling in P/Invoke: {native_content}"
    );
    assert!(
        native_content.contains("ulong DefaultClientNew("),
        "P/Invoke should return ulong (scalar AlefHandle, not IntPtr): {native_content}"
    );
}

#[test]
fn record_method_bool_param_crosses_as_the_c_int_the_header_declares() {
    let backend = CsharpBackend;
    let config = minimal_csharp_config("test");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "TableParserConfig".to_string(),
            rust_path: "test::TableParserConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "with_table_detection".to_string(),
                params: vec![ParamDef {
                    name: "enable".to_string(),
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
                return_type: TypeRef::Named("TableParserConfig".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: "Enable table detection.".to_string(),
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

    let files = backend.generate_bindings(&api, &config).unwrap();

    let config_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("TableParserConfig.cs"))
        .expect("TableParserConfig.cs should be generated");

    let native_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("NativeMethods.cs"))
        .expect("NativeMethods.cs should be generated");

    assert!(
        native_file.content.contains("int enable"),
        "P/Invoke should declare the bool parameter at the C `int32_t` width: {}",
        native_file.content
    );

    assert!(
        config_file.content.contains("(enable ? 1 : 0)"),
        "Bool parameter should be widened to the C int the declaration expects: {}",
        config_file.content
    );
}

#[test]
fn test_receiver_selfhandle_freed_on_named_param_failure() {
    let backend = CsharpBackend;
    let config = minimal_csharp_config("test");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "SomeOther".to_string(),
                rust_path: "test::SomeOther".to_string(),
                original_rust_path: String::new(),
                fields: vec![FieldDef {
                    version: Default::default(),
                    name: "value".to_string(),
                    ty: TypeRef::Primitive(PrimitiveType::I32),
                    optional: false,
                    default: None,
                    typed_default: None,
                    doc: String::new(),
                    sanitized: false,
                    is_boxed: false,
                    type_rust_path: None,
                    cfg: None,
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
                name: "SomeConfig".to_string(),
                rust_path: "test::SomeConfig".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "with_param".to_string(),
                    params: vec![ParamDef {
                        name: "other".to_string(),
                        ty: TypeRef::Named("SomeOther".to_string()),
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
                    return_type: TypeRef::Named("SomeConfig".to_string()),
                    original_return_type: None,
                    is_async: false,
                    is_static: false,
                    error_type: Some("SomeError".to_string()),
                    doc: "Configure with other.".to_string(),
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
        ],
        functions: vec![],
        enums: vec![],
        errors: vec![ErrorDef {
            exception_base: None,
            name: "SomeError".to_string(),
            rust_path: "test::SomeError".to_string(),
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

    let files = backend.generate_bindings(&api, &config).unwrap();

    let config_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().contains("SomeConfig.cs"))
        .expect("SomeConfig.cs should be generated");

    let try_pos = config_file.content.find("try").expect("Should contain 'try' block");
    let other_handle_pos = config_file
        .content
        .find("otherHandle")
        .expect("Should contain 'otherHandle' for named param");
    assert!(
        try_pos < other_handle_pos,
        "try block must start BEFORE named param setup (otherHandle), \
         to ensure selfHandle is freed if FromJson fails: content={}",
        config_file.content
    );

    assert!(
        config_file.content.contains("NativeMethods.SomeConfigFree(selfHandle)"),
        "selfHandle must be freed in finally block: {}",
        config_file.content
    );
}

#[test]
fn test_record_static_factory_named_param_emits_handle_marshaling() {
    let backend = CsharpBackend;
    let config = minimal_csharp_config("test");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![
            TypeDef {
                name: "TextParseResult".to_string(),
                rust_path: "test::TextParseResult".to_string(),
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
                name: "ParseResult".to_string(),
                rust_path: "test::ParseResult".to_string(),
                original_rust_path: String::new(),
                fields: vec![],
                methods: vec![MethodDef {
                    name: "from_text".to_string(),
                    params: vec![ParamDef {
                        name: "text_result".to_string(),
                        ty: TypeRef::Named("TextParseResult".to_string()),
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
                    return_type: TypeRef::Named("ParseResult".to_string()),
                    original_return_type: None,
                    is_async: false,
                    is_static: true,
                    error_type: None,
                    doc: "Create from text parse result.".to_string(),
                    receiver: None,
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

    let files = backend.generate_bindings(&api, &config).unwrap();

    let result_file = files
        .iter()
        .find(|f| {
            let fname = f.path.to_string_lossy().to_string();
            fname.contains("ParseResult.cs") && !fname.contains("TextParseResult.cs")
        })
        .expect("ParseResult.cs should be generated");

    assert!(
        result_file.content.contains("FromJson"),
        "Should create handle using FromJson: {}",
        result_file.content
    );

    assert!(
        result_file.content.contains("try") && result_file.content.contains("finally"),
        "Should wrap native call in try/finally for cleanup: {}",
        result_file.content
    );

    assert!(
        result_file.content.contains("TextParseResultFree"),
        "Should free Named param handle: {}",
        result_file.content
    );
}

/// Compile-level check: generate C# for a record type whose instance method takes a `bool`
/// parameter, write all files to a temp directory, and invoke `dotnet build` to verify the
/// generated output is free of type errors (e.g. passing `int` to a `bool` P/Invoke param).
#[test]
fn test_bool_param_record_method_compiles_with_dotnet() {
    if !dotnet_is_runnable() {
        assert!(
            std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
            "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
        );
        eprintln!("dotnet not in PATH — skipping compile test");
        return;
    }

    let backend = CsharpBackend;
    let config = minimal_csharp_config("test");

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![TypeDef {
            name: "TableParserConfig".to_string(),
            rust_path: "test::TableParserConfig".to_string(),
            original_rust_path: String::new(),
            fields: vec![],
            methods: vec![MethodDef {
                name: "with_table_detection".to_string(),
                params: vec![ParamDef {
                    name: "enable".to_string(),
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
                return_type: TypeRef::Named("TableParserConfig".to_string()),
                original_return_type: None,
                is_async: false,
                is_static: false,
                error_type: None,
                doc: String::new(),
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
        }],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: std::collections::BTreeMap::new(),
        excluded_trait_names: std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = backend.generate_bindings(&api, &config).unwrap();

    let tmp = tempfile::tempdir().expect("failed to create temp dir");
    for file in &files {
        let dest = tmp.path().join(&file.path);
        if let Some(parent) = dest.parent() {
            std::fs::create_dir_all(parent).expect("failed to create dir");
        }
        std::fs::write(&dest, &file.content).expect("failed to write generated file");
    }

    let csproj_dir = tmp.path().join("packages/csharp");
    std::fs::create_dir_all(&csproj_dir).unwrap();
    std::fs::write(
        csproj_dir.join("Compilation.csproj"),
        "<Project Sdk=\"Microsoft.NET.Sdk\">\n\
         <PropertyGroup>\n\
           <TargetFramework>net8.0</TargetFramework>\n\
           <OutputType>Library</OutputType>\n\
           <NuGetAudit>false</NuGetAudit>\n\
         </PropertyGroup>\n\
         </Project>\n",
    )
    .expect("failed to write csproj");

    let output = std::process::Command::new("dotnet")
        .args(["build", "--nologo", "-v:quiet"])
        .current_dir(&csproj_dir)
        .output()
        .expect("failed to spawn dotnet build");

    assert!(
        output.status.success(),
        "dotnet build failed — the generated C# does not compile.\n\
         This catches type mismatches such as passing int to a bool P/Invoke parameter.\n\
         stdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}
