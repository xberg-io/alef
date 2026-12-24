use super::*;

/// The extraction-shaped result must cross through the per-field accessors, not a whole-result
/// `_to_json` payload, and the generated C# must compile.
#[test]
fn extraction_shaped_result_decodes_through_accessors_and_compiles() {
    let api = extraction_shaped_api();
    let config = minimal_csharp_config("test");
    let files = CsharpBackend
        .generate_bindings(&api, &config)
        .expect("generate csharp bindings");

    let decoders = generated_file(&files, "NativeDecoders.cs");
    assert!(
        decoders.contains("ExtractionResultFromHandle(ulong handle)"),
        "{decoders}"
    );
    assert!(
        decoders.contains("NativeMethods.ExtractionResultFieldContent(handle, out UIntPtr len0)"),
        "the Bytes field must use the out-param accessor:\n{decoders}"
    );
    assert!(
        decoders.contains("NativeMethods.ExtractionResultFieldImagesLen(handle)"),
        "the Vec<Bytes> field must use _len:\n{decoders}"
    );
    assert!(
        decoders.contains("field2 = ExtractedDocumentFromHandle(elemHandle2)"),
        "the nested Named type must recurse into its decoder:\n{decoders}"
    );
    assert!(
        decoders.contains("NativeMethods.MetadataToJson(elemHandle4)"),
        "a non-planned nested type keeps the per-field JSON fallback:\n{decoders}"
    );
    assert!(
        !decoders.contains("NativeMethods.ExtractionResultToJson("),
        "no whole-result _to_json call may remain for a planned type:\n{decoders}"
    );

    let native = generated_file(&files, "NativeMethods.cs");
    assert!(
        native.contains("internal static extern IntPtr ExtractionResultFieldContent(ulong handle, out UIntPtr len);"),
        "{native}"
    );
    assert!(
        native.contains("internal static extern void ExtractedImageFree(ulong ptr);"),
        "nested planned types need their free declaration:\n{native}"
    );

    let wrapper = files
        .iter()
        .find(|file| file.content.contains("public static ExtractionResult Extract("))
        .unwrap_or_else(|| panic!("missing the Extract wrapper"));
    assert!(
        wrapper
            .content
            .contains("NativeDecoders.ExtractionResultFromHandle(nativeResult)"),
        "the return path must route through the decoder:\n{}",
        wrapper.content
    );
    assert!(
        !wrapper.content.contains("ExtractionResultToJson"),
        "the return path must not call _to_json for a planned type:\n{}",
        wrapper.content
    );

    if !dotnet_is_runnable() {
        assert!(
            std::env::var_os("ALEF_REQUIRE_DOTNET").is_none(),
            "ALEF_REQUIRE_DOTNET is set but dotnet is unavailable"
        );
        eprintln!("dotnet not in PATH — skipping compile check for the extraction fixture");
        return;
    }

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
        "dotnet build failed — the extraction-shaped decoder does not compile.\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
}

#[test]
fn test_trait_bridge_clear_method_uses_clear_fn_name_not_trait_name() {
    let backend = CsharpBackend;
    let mut config = minimal_csharp_config("test");

    config.replace_trait_bridges(vec![
        alef::core::config::TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "TextBackend".to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: Some("register_text_backend".to_string()),
            unregister_fn: Some("unregister_text_backend".to_string()),
            clear_fn: Some("clear_text_backends".to_string()),
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: vec![],
            ffi_skip_methods: vec![],
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        },
        alef::core::config::TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "PostProcessor".to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: Some("register_post_processor".to_string()),
            unregister_fn: Some("unregister_post_processor".to_string()),
            clear_fn: Some("clear_post_processors".to_string()),
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: vec![],
            ffi_skip_methods: vec![],
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        },
    ]);

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "test".to_string(),
        version: "0.1.0".to_string(),
        types: vec![],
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

    let wrapper_file = files
        .iter()
        .find(|f| {
            let path_str = f.path.to_string_lossy();
            path_str.ends_with("SampleCrateConverter.cs")
                || (path_str.ends_with(".cs") && f.content.contains("public static void Clear"))
        })
        .unwrap_or_else(|| {
            panic!(
                "No wrapper file with Clear* methods found. Generated files: {:?}",
                files
                    .iter()
                    .map(|f| f.path.to_string_lossy().into_owned())
                    .collect::<Vec<_>>()
            )
        });

    let content = &wrapper_file.content;

    assert!(
        content.contains("public static void ClearTextBackends()"),
        "Expected method ClearTextBackends (from clear_text_backends), but not found.\n\
         Check that method naming derives from clear_fn, not trait name.\nContent:\n{}",
        content
    );

    assert!(
        content.contains("public static void ClearPostProcessors()"),
        "Expected method ClearPostProcessors (from clear_post_processors), but not found.\n\
         Check that method naming derives from clear_fn, not trait name.\nContent:\n{}",
        content
    );

    assert!(
        !content.contains("public static void ClearTextBackend()"),
        "Found incorrect method ClearTextBackend (singular). \
         Method name must derive from clear_fn (clear_text_backends → ClearTextBackends), not trait name."
    );

    assert!(
        !content.contains("public static void ClearPostProcessor()"),
        "Found incorrect method ClearPostProcessor (singular). \
         Method name must derive from clear_fn (clear_post_processors → ClearPostProcessors), not trait name."
    );
}
