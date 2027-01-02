use super::*;

#[test]
fn default_config_param_stays_required_without_a_from_json_helper() {
    // No serde on the type means `gen_rust_crate` emits no `create<Type>FromJson` helper, so
    // the fallback must not name one. The parameter stays required rather than emitting a
    // call to a function that was never generated.
    let mut threshold = make_field("threshold", TypeRef::Primitive(PrimitiveType::U32), false);
    threshold.typed_default = Some(DefaultValue::FunctionCall("default_threshold".to_string()));
    let mut sink_config = make_type("SinkConfig", vec![threshold]);
    sink_config.has_default = true;
    sink_config.has_serde = false;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![sink_config],
        functions: vec![FunctionDef {
            name: "drain".into(),
            rust_path: "demo::drain".into(),
            original_rust_path: String::new(),
            params: vec![make_param("config", TypeRef::Named("SinkConfig".to_string()))],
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = find_dart_src(&files).expect("src dart file should be emitted");

    assert!(
        content.contains("static Future<void> drain(SinkConfig config) async {"),
        "config should stay required without a from-json helper: {content}"
    );
    assert!(
        !content.contains("createSinkConfigFromJson"),
        "must not call a helper that was never generated: {content}"
    );
}

#[test]
fn default_config_param_synthesizes_expression_from_type_metadata() {
    let mut enabled = make_field("enabled", TypeRef::Primitive(PrimitiveType::Bool), false);
    enabled.typed_default = Some(DefaultValue::BoolLiteral(true));
    let mut retry_count = make_field("retry_count", TypeRef::Primitive(PrimitiveType::U32), false);
    retry_count.typed_default = Some(DefaultValue::IntLiteral(2));
    let mut strategy = make_field("strategy", TypeRef::Named("Strategy".to_string()), false);
    strategy.typed_default = Some(DefaultValue::EnumVariant("Balanced".to_string()));
    let mut example_config = make_type("ExampleConfig", vec![enabled, retry_count, strategy]);
    example_config.has_default = true;

    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo-crate".into(),
        version: "0.1.0".into(),
        types: vec![example_config],
        functions: vec![FunctionDef {
            name: "run_example".into(),
            rust_path: "demo::run_example".into(),
            original_rust_path: String::new(),
            params: vec![make_param("config", TypeRef::Named("ExampleConfig".to_string()))],
            return_type: TypeRef::String,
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
            name: "Strategy".into(),
            rust_path: "demo::Strategy".into(),
            original_rust_path: String::new(),
            variants: vec![EnumVariant {
                is_non_exhaustive: false,
                serde_untagged: false,
                name: "Balanced".into(),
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
    let content = find_dart_src(&files).expect("src dart file should be emitted");

    assert!(
        content.contains("static Future<String> runExample({ExampleConfig? config}) async {"),
        "config should be optional: {content}"
    );
    assert!(
        content.contains("config: config ?? ExampleConfig(enabled: true, retryCount: PlatformInt64Util.from(2), strategy: Strategy.balanced)"),
        "config should use metadata-derived defaults: {content}"
    );
    assert!(
        !content.contains("DEFAULT_EXTRACTION_CONFIG") && !content.contains("ExtractionConfig("),
        "Dart defaults should not use the removed ExtractionConfig special case: {content}"
    );
}

#[test]
fn async_function_emits_future_return_and_async_keyword() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "fetch_data".into(),
            rust_path: "demo::fetch_data".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("/src/demo_crate.dart")
        })
        .map(|f| f.content.as_str())
        .expect("missing src/demo_crate.dart");
    assert!(
        content.contains("static Future<String> fetchData() async {"),
        "missing async method: {content}"
    );
    assert!(
        content.contains("return await rust_bridge.fetchData();"),
        "missing await bridge call: {content}"
    );
}

#[test]
fn error_returning_function_emits_doc_comment() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![],
        functions: vec![FunctionDef {
            name: "parse_input".into(),
            rust_path: "demo::parse_input".into(),
            original_rust_path: String::new(),
            params: vec![make_param("raw", TypeRef::String)],
            return_type: TypeRef::String,
            original_return_type: None,
            is_async: false,
            error_type: Some("ParseError".into()),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = files
        .iter()
        .find(|f| {
            f.path
                .to_string_lossy()
                .replace('\\', "/")
                .ends_with("/src/demo_crate.dart")
        })
        .map(|f| f.content.as_str())
        .expect("missing src/demo_crate.dart");
    assert!(
        content.contains("/// throws ParseError on failure"),
        "missing error doc comment: {content}"
    );
    assert!(
        content.contains("static Future<String> parseInput(String raw) async {"),
        "missing async parseInput method: {content}"
    );
}

#[test]
#[ignore = "FRB style: types/enums/errors are emitted by flutter_rust_bridge, not alef"]
fn error_type_emits_sealed_class_hierarchy() {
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
        content.contains("sealed class ApiError implements Exception {"),
        "missing sealed error class: {content}"
    );
    assert!(
        content.contains("final class NotFound implements ApiError {"),
        "missing NotFound: {content}"
    );
    assert!(
        content.contains("String get message => 'Resource not found'"),
        "missing message getter: {content}"
    );
    assert!(
        content.contains("final class InvalidFormat implements ApiError {"),
        "missing InvalidFormat: {content}"
    );
    assert!(content.contains("final int lineNumber;"), "missing field: {content}");
}

#[test]
#[ignore = "FRB style: types/enums/errors are emitted by flutter_rust_bridge, not alef"]
fn bytes_field_adds_typed_data_import() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
        types: vec![make_type("Blob", vec![make_field("data", TypeRef::Bytes, false)])],
        functions: vec![],
        enums: vec![],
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
        content.contains("import 'dart:typed_data';"),
        "missing typed_data import: {content}"
    );
    assert!(
        content.contains("final Uint8List data;"),
        "missing Uint8List field: {content}"
    );
}

#[test]
fn output_path_uses_module_name() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "my-lib".into(),
        version: "0.1.0".into(),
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
    let mut config = make_config();
    config.name = "my-lib".to_string();

    let files = DartBackend.generate_bindings(&api, &config).unwrap();
    if !files.is_empty() {
        let path_str = files[0].path.to_string_lossy();
        assert!(path_str.ends_with("my_lib.dart"), "wrong output path: {path_str}");
    }
}

#[test]
fn no_trait_bridges_emit_empty_traits_dart_stub() {
    let api = ApiSurface {
        docs_only: Default::default(),
        unresolved_modules: Vec::new(),
        crate_name: "demo".into(),
        version: "0.1.0".into(),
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

    let files = DartBackend.generate_bindings(&api, &make_config()).unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted as an exported stub");
    assert!(
        content.contains("Traits module (empty in Dart as Dart does not have trait systems like Rust)."),
        "traits.dart should be an empty stub without trait_bridges config: {content}"
    );
    assert!(
        !content.contains("abstract class"),
        "empty traits.dart stub must not declare trait classes: {content}"
    );
}

#[test]
fn single_trait_bridge_emits_traits_dart_with_abstract_class() {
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
        content.contains("// Generated by alef. Do not edit by hand."),
        "missing header: {content}"
    );
    assert!(
        content.contains("abstract class OcrBackend {"),
        "missing abstract class: {content}"
    );
    assert!(
        content.contains("Future<String> processImage(Uint8List bytes);"),
        "missing abstract method: {content}"
    );
    assert!(
        !content.contains("SyncExtractor"),
        "traits.dart must not emit production-only fallback trait stubs: {content}"
    );
}

#[test]
fn traits_dart_declares_defaulted_method_as_concrete_override() {
    let mut defaulted = make_method(
        "capabilities",
        vec![],
        TypeRef::Named("RendererCapabilities".to_string()),
        false,
    );
    defaulted.has_default_impl = true;
    let required = make_method(
        "render_result",
        vec![make_param("result", TypeRef::String)],
        TypeRef::String,
        false,
    );
    let trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![required, defaulted]);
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
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    assert!(
        content.contains("Future<String> renderResult(String result);"),
        "required method must stay abstract: {content}"
    );
    assert!(
        content.contains("Future<RendererCapabilities> capabilities() async {")
            && !content.contains("Future<RendererCapabilities> capabilities();"),
        "defaulted method must be a concrete overridable member, not abstract: {content}"
    );
    assert!(
        content.contains("throw UnsupportedError(\"Renderer.capabilities is a Rust default"),
        "a directly called unoverridden default member must fail clearly: {content}"
    );
    assert!(
        content.contains("Optional override (not required)") && content.contains("capabilities("),
        "defaulted method must remain documented as an optional override: {content}"
    );
    assert!(
        content.contains("// Optional (omit to use the Rust default):")
            && content.contains("// capabilities: (...) => myInstance.capabilities(...),"),
        "factory example must show the defaulted callback as optional: {content}"
    );
    assert!(
        content.contains("class MyRenderer extends Renderer {")
            && content.contains("///   Future<String> renderResult(...) async { ... }"),
        "example class must extend the abstract class so optional overrides compile: {content}"
    );
}

#[test]
#[allow(
    clippy::print_stderr,
    reason = "report toolchain-dependent skipped compatibility probe"
)]
fn traits_dart_extending_host_compiles_without_overriding_defaulted_method() {
    let mut defaulted = make_method("capabilities", vec![], TypeRef::String, false);
    defaulted.has_default_impl = true;
    let required = make_method(
        "render_result",
        vec![make_param("result", TypeRef::String)],
        TypeRef::String,
        false,
    );
    let trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![required, defaulted]);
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
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");
    let class_start = content
        .find("abstract class Renderer {")
        .expect("abstract class Renderer missing");
    let class_end = content[class_start..]
        .find("\n}\n")
        .map(|index| class_start + index + 3)
        .expect("abstract class closing brace missing");
    let abstract_class = &content[class_start..class_end];
    assert!(
        abstract_class.contains("Future<String> renderResult(String result);")
            && abstract_class.contains("Future<String> capabilities() async {"),
        "abstract class must expose required and concrete defaulted members: {abstract_class}"
    );

    let dart = Command::new("dart").arg("--version").output();
    let Ok(version) = dart else {
        eprintln!("SKIP Dart extends compatibility: dart is unavailable");
        return;
    };
    assert!(version.status.success(), "dart --version failed");

    let dir = tempfile::tempdir().unwrap();
    let good = dir.path().join("good.dart");
    std::fs::write(
        &good,
        format!(
            "{abstract_class}\n\
             class OldRenderer extends Renderer {{\n\
               @override\n\
               Future<String> renderResult(String result) async => result;\n\
             }}\n\
             void main() {{ final Renderer r = OldRenderer(); print(r); }}\n"
        ),
    )
    .unwrap();
    let analyze_good = Command::new("dart")
        .args(["analyze", "--fatal-infos"])
        .arg(dir.path())
        .output()
        .expect("run dart analyze on extending host");
    assert!(
        analyze_good.status.success(),
        "host extending the abstract class must compile without overriding the defaulted method:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&analyze_good.stdout),
        String::from_utf8_lossy(&analyze_good.stderr)
    );

    let bad_dir = tempfile::tempdir().unwrap();
    std::fs::write(
        bad_dir.path().join("bad.dart"),
        format!("{abstract_class}\nclass BadRenderer extends Renderer {{}}\n"),
    )
    .unwrap();
    let analyze_bad = Command::new("dart")
        .args(["analyze", "--fatal-infos"])
        .arg(bad_dir.path())
        .output()
        .expect("run dart analyze negative control");
    assert!(
        !analyze_bad.status.success(),
        "negative control missing a required method must fail dart analyze:\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&analyze_bad.stdout),
        String::from_utf8_lossy(&analyze_bad.stderr)
    );
}

#[test]
fn traits_dart_offers_mutating_defaults_as_optional_and_omits_unbridgeable_ones() {
    let mut mut_default = make_method("mut_default", vec![], TypeRef::String, false);
    mut_default.has_default_impl = true;
    mut_default.receiver = Some(ReceiverKind::RefMut);
    let mut owned_default = make_method("owned_default", vec![], TypeRef::String, false);
    owned_default.has_default_impl = true;
    owned_default.receiver = Some(ReceiverKind::Owned);
    let mut static_default = make_method("static_default", vec![], TypeRef::String, false);
    static_default.has_default_impl = true;
    static_default.is_static = true;
    static_default.receiver = None;
    let mut ref_return = make_method("ref_default", vec![], TypeRef::Vec(Box::new(TypeRef::String)), false);
    ref_return.has_default_impl = true;
    ref_return.returns_ref = true;

    let trait_def = make_trait(
        "Renderer",
        "demo_crate::Renderer",
        vec![
            make_method(
                "render_result",
                vec![make_param("result", TypeRef::String)],
                TypeRef::String,
                false,
            ),
            mut_default,
            owned_default,
            static_default,
            ref_return,
        ],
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
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    for name in ["mutDefault", "ownedDefault"] {
        assert!(
            content.contains(&format!("// {name}: (...) => myInstance.{name}(...),")),
            "defaulted method `{name}` must be documented as an optional callback: {content}"
        );
        assert!(
            !content.contains(&format!("Future<String> {name}();")),
            "defaulted method `{name}` must not become a required interface member: {content}"
        );
    }
    for name in ["staticDefault", "refDefault"] {
        assert!(
            !content.contains(&format!(" {name}(")),
            "unbridgeable defaulted method `{name}` must stay out of the Dart class/docs: {content}"
        );
    }
    assert!(
        content.contains("Future<String> renderResult(String result);"),
        "required method must remain: {content}"
    );
}

#[test]
fn traits_dart_method_docs_clean_intradoc_links_to_dart_member_names() {
    let mut method = make_method("capabilities", vec![], TypeRef::String, false);
    method.doc = concat!(
        "A renderer that writes page content must also set ",
        "[`page_content`](RendererCapabilities::page_content) and call ",
        "[`paragraph_text`](RendererCapabilities::paragraph_text).",
    )
    .to_string();
    let trait_def = make_trait("Renderer", "demo_crate::Renderer", vec![method]);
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
        .generate_bindings(&api, &make_config_with_bridge("Renderer"))
        .unwrap();
    let content = find_traits_dart(&files).expect("traits.dart should be emitted");

    assert!(
        content
            .contains("/// A renderer that writes page content must also set `pageContent` and call `paragraphText`."),
        "trait docs must clean Rust intra-doc member links to Dart member names: {content}"
    );
    assert!(
        !content.contains("[`page_content`]") && !content.contains("[`paragraph_text`]"),
        "raw Rust intra-doc links must not remain in traits.dart: {content}"
    );
}

#[test]
fn traits_dart_path_is_under_lib_src() {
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

    let files = DartBackend
        .generate_bindings(&api, &make_config_with_bridge("Validator"))
        .unwrap();
    let traits_file = files
        .iter()
        .find(|f| f.path.to_string_lossy().ends_with("traits.dart"))
        .expect("traits.dart should be emitted");

    let path_str = traits_file.path.to_string_lossy();
    assert!(
        path_str.contains("packages/dart/lib/src/traits.dart"),
        "wrong path for traits.dart: {path_str}"
    );
}
