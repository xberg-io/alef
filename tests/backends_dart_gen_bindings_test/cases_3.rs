use super::*;

#[test]
fn multiple_trait_bridges_emit_multiple_abstract_classes() {
    let ocr_trait = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            true,
        )],
    );
    let validator_trait = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![ocr_trait, validator_trait],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let mut config = make_config();
    config.replace_trait_bridges(vec![
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "OcrBackend".to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: None,

            unregister_fn: None,

            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: vec![],
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        },
        TraitBridgeConfig {
            exclude_functions: Vec::new(),
            trait_name: "Validator".to_string(),
            super_trait: None,
            registry_getter: None,
            register_fn: None,

            unregister_fn: None,

            clear_fn: None,
            type_alias: None,
            param_name: None,
            register_extra_args: None,
            exclude_languages: vec![],
            ffi_skip_methods: Vec::new(),
            bind_via: alef::core::config::BridgeBinding::FunctionParam,
            options_type: None,
            options_field: None,
            context_type: None,
            result_type: None,
        },
    ]);

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    assert!(
        content.contains("abstract class OcrBackend {"),
        "missing OcrBackend: {content}"
    );
    assert!(
        content.contains("abstract class Validator {"),
        "missing Validator: {content}"
    );
    assert!(
        content.contains("Future<String> extractText(Uint8List data);"),
        "missing extractText: {content}"
    );
    assert!(
        content.contains("Future<bool> validate(String input);"),
        "missing validate: {content}"
    );
}

#[test]
fn excluded_trait_bridge_emits_empty_traits_dart_stub() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            true,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let mut config = make_config();
    config.replace_trait_bridges(vec![TraitBridgeConfig {
        exclude_functions: Vec::new(),
        trait_name: "OcrBackend".to_string(),
        super_trait: None,
        registry_getter: None,
        register_fn: None,

        unregister_fn: None,

        clear_fn: None,
        type_alias: None,
        param_name: None,
        register_extra_args: None,
        exclude_languages: vec!["dart".to_string()],
        ffi_skip_methods: Vec::new(),
        bind_via: alef::core::config::BridgeBinding::FunctionParam,
        options_type: None,
        options_field: None,
        context_type: None,
        result_type: None,
    }]);

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted as an exported stub");
    assert!(
        content.contains("Traits module (empty in Dart as Dart does not have trait systems like Rust)."),
        "traits.dart should be an empty stub when all trait bridges exclude Dart: {content}"
    );
    assert!(
        !content.contains("abstract class OcrBackend"),
        "excluded Dart trait bridge must not appear in traits.dart: {content}"
    );
}

#[test]
fn traits_dart_includes_typed_data_import_for_bytes_param() {
    let trait_def = make_trait(
        "ImageProcessor",
        "demo_crate::ImageProcessor",
        vec![make_method(
            "process",
            vec![make_param("raw", TypeRef::Bytes)],
            TypeRef::Bytes,
            true,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("ImageProcessor"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    assert!(
        content.contains("import 'dart:typed_data';"),
        "missing dart:typed_data import for Bytes type: {content}"
    );
    assert!(
        content.contains("Future<Uint8List> process(Uint8List raw);"),
        "missing method: {content}"
    );
}

#[test]
fn traits_dart_doc_comment_shows_registration_pattern() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "process_image",
            vec![make_param("bytes", TypeRef::Bytes)],
            TypeRef::String,
            true,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };

    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("OcrBackend"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    assert!(
        content.contains("createOcrBackendDartImpl("),
        "doc comment should show createOcrBackendDartImpl factory: {content}"
    );
    assert!(
        content.contains("class MyOcrBackend extends OcrBackend"),
        "doc comment should show example class: {content}"
    );
}

#[test]
fn dart_traits_preserve_excluded_named_type_as_explicit_bridge_type() {
    let trait_def = make_trait(
        "DocumentExtractor",
        "demo_crate::DocumentExtractor",
        vec![
            make_method(
                "extract_bytes",
                vec![make_param("content", TypeRef::Bytes)],
                TypeRef::Named("HiddenDocument".to_string()),
                true,
            ),
            make_method(
                "render",
                vec![make_param("doc", TypeRef::Named("HiddenDocument".to_string()))],
                TypeRef::String,
                true,
            ),
        ],
    );
    let mut excluded_type_paths = ::std::collections::BTreeMap::new();
    excluded_type_paths.insert(
        "HiddenDocument".to_string(),
        "demo_crate::types::hidden::HiddenDocument".to_string(),
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths,
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("DocumentExtractor");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let traits = find_traits_src(&files).expect("traits.dart should be emitted");

    assert!(
        traits.contains("import 'demo_crate_bridge_generated/lib.dart';"),
        "traits.dart must import the FRB public bridge types: {traits}"
    );
    assert!(
        !traits.contains("final class HiddenDocumentBridge"),
        "traits.dart must not redeclare the FRB-owned HiddenDocumentBridge type: {traits}"
    );
    assert!(
        traits.contains("Future<HiddenDocumentBridge> extractBytes"),
        "excluded return must use the explicit carrier: {traits}"
    );
    assert!(
        traits.contains("Future<String> render(HiddenDocumentBridge doc);"),
        "excluded params must use the bridge type: {traits}"
    );
    assert!(
        !traits.contains("Future<ExtractionResult> extractBytes"),
        "excluded type must not be substituted to another DTO: {traits}"
    );
}

/// When `register_fn`, `unregister_fn`, and `clear_fn` are all set, the generated Dart
/// wrapper class must contain matching static methods delegating to the FRB free functions.
#[test]
fn dart_bridge_class_emits_register_unregister_clear_wrappers_when_all_configured() {
    let trait_def = make_trait(
        "OcrBackend",
        "demo_crate::OcrBackend",
        vec![make_method(
            "extract_text",
            vec![make_param("data", TypeRef::Bytes)],
            TypeRef::String,
            true,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_full_bridge("OcrBackend");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    let content = find_dart_src(&files).expect("src dart file should be emitted");

    assert!(
        content.contains("static Future<void> registerOcrBackend(OcrBackendDartImpl impl) async {"),
        "missing registerOcrBackend wrapper: {content}"
    );
    assert!(
        content.contains("await rust_bridge.registerOcrBackend(impl: impl);"),
        "registerOcrBackend must delegate to rust_bridge: {content}"
    );

    assert!(
        content.contains("static Future<void> unregisterOcrBackend(String name) async {"),
        "missing unregisterOcrBackend wrapper: {content}"
    );
    assert!(
        content.contains("await rust_bridge.unregisterOcrBackend(name: name);"),
        "unregisterOcrBackend must delegate to rust_bridge: {content}"
    );

    assert!(
        content.contains("static Future<void> clearOcrBackends() async {"),
        "missing clearOcrBackends wrapper: {content}"
    );
    assert!(
        content.contains("await rust_bridge.clearOcrBackends();"),
        "clearOcrBackends must delegate to rust_bridge: {content}"
    );
}

/// When `unregister_fn` and `clear_fn` are both None, neither wrapper should be emitted.
#[test]
fn dart_bridge_class_does_not_emit_unregister_or_clear_when_not_configured() {
    let trait_def = make_trait(
        "Validator",
        "demo_crate::Validator",
        vec![make_method(
            "validate",
            vec![make_param("input", TypeRef::String)],
            TypeRef::Primitive(PrimitiveType::Bool),
            false,
        )],
    );
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![trait_def],
        functions: vec![],
        enums: vec![],
        errors: vec![],
        excluded_type_paths: ::std::collections::BTreeMap::new(),
        excluded_trait_names: ::std::collections::HashSet::new(),
        services: vec![],
        handler_contracts: vec![],
        unsupported_public_items: Vec::new(),
    };
    let config = make_config_with_bridge("Validator");
    let files = DartBackend.generate_bindings(&api, &config).unwrap();

    let dart_src = find_dart_src(&files).expect("src dart file should still be emitted");
    assert!(
        !dart_src.contains("unregisterValidator"),
        "no unregister wrapper should be emitted: {dart_src}"
    );
    assert!(
        !dart_src.contains("clearValidators"),
        "no clear wrapper should be emitted: {dart_src}"
    );
}

#[test]
#[ignore = "FRB style: types/enums/errors are emitted by flutter_rust_bridge, not alef"]
fn enum_variant_named_default_is_escaped() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "HtmlTheme".into(),
            rust_path: "demo::HtmlTheme".into(),
            original_rust_path: String::new(),
            variants: vec![
                EnumVariant {
                    is_non_exhaustive: false,
                    serde_untagged: false,
                    name: "Default".into(),
                    fields: vec![],
                    doc: String::new(),
                    is_default: true,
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
                    name: "Dark".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("default_"),
        "reserved keyword `default` must be escaped to `default_`: {content}"
    );
    assert!(
        !content.contains("  default,") && !content.contains("  default;"),
        "bare `default` identifier must not appear as enum variant: {content}"
    );
}

#[test]
#[ignore = "FRB style: types/enums/errors are emitted by flutter_rust_bridge, not alef"]
fn tuple_variant_with_numeric_field_name_is_escaped() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![],
        enums: vec![EnumDef {
            is_non_exhaustive: false,
            name: "FormatMetadata".into(),
            rust_path: "demo::FormatMetadata".into(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Pdf".into(),
                fields: vec![make_field("0", TypeRef::String, false)],
                doc: String::new(),
                is_default: false,
                serde_rename: None,
                is_tuple: true,
                sensitive: false,
                binding_excluded: false,
                binding_exclusion_reason: None,
                originally_had_data_fields: false,
                cfg: None,
                version: Default::default(),
            }],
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;
    assert!(
        content.contains("final String field0;"),
        "numeric field name `0` must be renamed to `field0`: {content}"
    );
    assert!(
        content.contains("Pdf(this.field0);"),
        "constructor must use `field0`: {content}"
    );
    assert!(
        !content.contains("final String 0;"),
        "bare numeric identifier `0` must not appear: {content}"
    );
}

#[test]
#[ignore = "FRB style: types/enums/errors are emitted by flutter_rust_bridge, not alef"]
fn error_message_template_strips_placeholders_and_escapes_special_chars() {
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
            name: "PluginError".into(),
            rust_path: "demo::PluginError".into(),
            original_rust_path: String::new(),
            variants: vec![
                ErrorVariant {
                    doc_hidden: false,
                    name: "Plugin".into(),
                    error_code: None,
                    message_template: Some("Plugin error in '{plugin_name}': {message}".into()),
                    fields: vec![
                        make_field("plugin_name", TypeRef::String, false),
                        make_field("message", TypeRef::String, false),
                    ],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: false,
                    doc: String::new(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "WithBackslash".into(),
                    error_code: None,
                    message_template: Some("Path C:\\Users\\{name}".into()),
                    fields: vec![make_field("name", TypeRef::String, false)],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
                    is_tuple: false,
                    doc: String::new(),
                },
                ErrorVariant {
                    doc_hidden: false,
                    name: "WithDollar".into(),
                    error_code: None,
                    message_template: Some("Cost: ${amount}".into()),
                    fields: vec![make_field("amount", TypeRef::Primitive(PrimitiveType::I32), false)],
                    has_source: false,
                    has_from: false,
                    is_transparent: false,
                    is_unit: false,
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = &files[0].content;

    assert!(
        !content.contains("{plugin_name}") && !content.contains("{message}") && !content.contains("{amount}"),
        "thiserror placeholders must be stripped from runtime messages: {content}"
    );
    assert!(
        content.contains("String get message => 'Plugin error in';"),
        "expected stripped Plugin message: {content}"
    );
    assert!(
        content.contains(r"String get message => 'Path C:\\Users\\';"),
        "backslashes in surviving prose must be escaped as \\\\: {content}"
    );
    assert!(
        content.contains(r"String get message => 'Cost: \$';"),
        "dollar sign in surviving prose must be escaped as \\$: {content}"
    );
}

/// The README example starts with `await RustLib.init()`, so `package:<name>/<name>.dart` must
/// export `RustLib`. Without the export, a user imports the private `src/` path.
#[test]
fn barrel_file_exports_the_rust_lib_init_symbol() {
    let content = barrel_content("");
    assert!(
        content.contains("export 'src/demo_crate_bridge_generated/frb_generated.dart' show RustLib;"),
        "barrel must export RustLib from the generated bridge: {content}"
    );
}

/// With `skip_frb` the bridge file is not generated, so the barrel must not export it.
#[test]
fn barrel_file_omits_the_rust_lib_export_when_frb_is_skipped() {
    let content = barrel_content("\n[crates.dart]\nskip_frb = true\n");
    assert!(
        !content.contains("frb_generated.dart"),
        "barrel must not export a bridge file that skip_frb leaves ungenerated: {content}"
    );
}
