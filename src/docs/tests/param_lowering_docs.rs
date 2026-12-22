use super::*;
use crate::core::ir::{DefaultValue, TypeDef};
use crate::docs::examples::render_function_example_with_api;
use crate::docs::formatting::{doc_type_with_optional, field_host_type_optional, format_field_default_for_type};
use crate::docs::signatures::render_function_signature;
use crate::docs::test_helpers::{TEST_CRATE_NAME, TEST_PREFIX, make_field, make_function, make_param};

fn defaultable_config(api: &mut ApiSurface, name: &str) {
    api.types.push(TypeDef {
        name: name.to_string(),
        rust_path: format!("mylib::{name}"),
        has_default: true,
        has_serde: true,
        fields: vec![make_field("value", TypeRef::String, false, None)],
        ..Default::default()
    });
}

#[test]
fn dart_optional_config_is_named_in_signature_example_and_table() {
    let mut api = make_minimal_api("0.1.0");
    defaultable_config(&mut api, "ExtractionConfig");
    let func = make_function(
        "extract",
        vec![
            make_param("input", TypeRef::Named("ExtractInput".to_string()), false),
            make_param("config", TypeRef::Named("ExtractionConfig".to_string()), false),
        ],
        TypeRef::Named("ExtractionResult".to_string()),
        true,
        None,
    );
    let sig = render_function_signature(&func, Language::Dart, TEST_PREFIX, TEST_CRATE_NAME, &api);
    assert!(sig.contains("{ExtractionConfig? config}"), "{sig}");
    let example =
        render_function_example_with_api(&func, Language::Dart, TEST_PREFIX, TEST_CRATE_NAME, &api, "DemoBridge");
    assert!(example.contains("await DemoBridge.extract("), "{example}");
    assert!(
        example.contains(r#"config: ExtractionConfig(value: "value")"#),
        "{example}"
    );
    let mut table = String::new();
    crate::docs::language_pages::push_parameters_table_for_test(
        &mut table,
        &func.params,
        &std::collections::HashMap::new(),
        Language::Dart,
        TEST_PREFIX,
        &api,
        true,
    );
    assert!(table.contains("| `config` | `ExtractionConfig?` | No |"), "{table}");
}

#[test]
fn dart_example_passes_every_required_named_argument_of_nested_values() {
    let mut api = make_minimal_api("0.1.0");
    api.enums.push(crate::core::ir::EnumDef {
        name: "Strategy".to_string(),
        variants: vec![crate::core::ir::EnumVariant {
            name: "ScannedPages".to_string(),
            fields: vec![make_field(
                "min_confidence",
                TypeRef::Primitive(crate::core::ir::PrimitiveType::F64),
                false,
                None,
            )],
            ..Default::default()
        }],
        ..Default::default()
    });
    api.types.push(TypeDef {
        name: "Input".to_string(),
        fields: vec![
            make_field("strategy", TypeRef::Named("Strategy".to_string()), false, None),
            make_field(
                "page_numbers",
                TypeRef::Vec(Box::new(TypeRef::Primitive(crate::core::ir::PrimitiveType::U32))),
                false,
                None,
            ),
            make_field("uri", TypeRef::String, true, None),
        ],
        ..Default::default()
    });
    let func = make_function(
        "run",
        vec![make_param("input", TypeRef::Named("Input".to_string()), false)],
        TypeRef::Unit,
        false,
        None,
    );

    let example =
        render_function_example_with_api(&func, Language::Dart, TEST_PREFIX, TEST_CRATE_NAME, &api, "DemoBridge");

    assert!(
        example.contains("await DemoBridge.run(Input(strategy: Strategy.scannedPages(minConfidence: 0.5), pageNumbers: Int64List(0)));"),
        "{example}"
    );
}

#[test]
fn elixir_keyword_opts_function_uses_keyword_signature_example_and_required_column() {
    let mut api = make_minimal_api("0.1.0");
    defaultable_config(&mut api, "ExtractInput");
    defaultable_config(&mut api, "ExtractionConfig");
    let func = make_function(
        "extract",
        vec![
            make_param("input", TypeRef::Named("ExtractInput".to_string()), false),
            make_param("config", TypeRef::Named("ExtractionConfig".to_string()), false),
        ],
        TypeRef::Named("ExtractionResult".to_string()),
        true,
        None,
    );
    let sig = render_function_signature(&func, Language::Elixir, TEST_PREFIX, TEST_CRATE_NAME, &api);
    assert!(sig.contains(r"def extract(opts \\ [])"), "{sig}");
    let example = render_function_example_with_api(&func, Language::Elixir, TEST_PREFIX, TEST_CRATE_NAME, &api, "");
    assert!(example.contains("extract(input: %{}, config: %{})"), "{example}");
    let mut table = String::new();
    crate::docs::language_pages::push_parameters_table_for_test(
        &mut table,
        &func.params,
        &std::collections::HashMap::new(),
        Language::Elixir,
        TEST_PREFIX,
        &api,
        true,
    );
    assert!(table.contains("| `config` | `ExtractionConfig` | No |"), "{table}");
}

#[test]
fn java_host_field_type_is_nullable_boxed_and_php_default_is_core_only() {
    let mut api = make_minimal_api("0.1.0");
    let java_owner = TypeDef {
        name: "ExtractionConfig".to_string(),
        fields: vec![make_field(
            "use_cache",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::Bool),
            false,
            Some(DefaultValue::BoolLiteral(true)),
        )],
        ..Default::default()
    };
    let java_field = &java_owner.fields[0];
    assert!(field_host_type_optional(java_field, Language::Java));
    assert_eq!(
        doc_type_with_optional(&java_field.ty, Language::Java, true, TEST_PREFIX),
        "@Nullable Boolean"
    );

    let php_owner = TypeDef {
        name: "CaptioningConfig".to_string(),
        fields: vec![make_field(
            "min_image_area",
            TypeRef::Primitive(crate::core::ir::PrimitiveType::U32),
            false,
            Some(DefaultValue::IntLiteral(1000)),
        )],
        ..Default::default()
    };
    let php_field = &php_owner.fields[0];
    let rendered = format_field_default_for_type(php_field, Language::Php, &api, TEST_PREFIX, Some(&php_owner));
    assert!(rendered.contains("core default"), "{rendered}");
    assert!(rendered.contains("where the binding provides it"), "{rendered}");
    assert!(rendered.contains("1000"), "{rendered}");
    let _ = &mut api;
}

fn table_for(func: &crate::core::ir::FunctionDef, api: &ApiSurface, free_function: bool) -> String {
    let mut table = String::new();
    crate::docs::language_pages::push_parameters_table_for_test(
        &mut table,
        &func.params,
        &std::collections::HashMap::new(),
        Language::Elixir,
        TEST_PREFIX,
        api,
        free_function,
    );
    table
}

#[test]
fn elixir_method_keeps_positional_required_parameters() {
    let mut api = make_minimal_api("0.1.0");
    defaultable_config(&mut api, "Config");
    let method = crate::docs::test_helpers::make_method(
        "run",
        vec![
            make_param("a", TypeRef::String, true),
            make_param("config", TypeRef::Named("Config".to_string()), false),
        ],
        TypeRef::Unit,
        false,
        true,
        None,
    );
    let example = crate::docs::examples::render_method_example(&method, "Owner", Language::Elixir, TEST_PREFIX);
    assert!(!example.contains("a: "), "{example}");

    let func = make_function("run", method.params.clone(), TypeRef::Unit, false, None);
    assert!(table_for(&func, &api, false).contains("| `config` | `Config` | Yes |"));
}

#[test]
fn elixir_visitor_bridge_function_documents_positional_arities() {
    let mut api = make_minimal_api("0.1.0");
    let func = make_function(
        "walk",
        vec![
            make_param("visitor", TypeRef::String, false),
            make_param("a", TypeRef::String, true),
            make_param("b", TypeRef::String, true),
        ],
        TypeRef::Unit,
        false,
        None,
    );
    api.functions.push(func.clone());
    let mut config = crate::docs::test_helpers::make_test_config();
    config.trait_bridges = vec![crate::core::config::TraitBridgeConfig {
        trait_name: "Visitor".to_string(),
        param_name: Some("visitor".to_string()),
        ..Default::default()
    }];

    let page = crate::docs::language_pages::render_function_for_test(&func, Language::Elixir, &config, &api);

    assert!(page.contains("def walk(visitor, a, b)"), "{page}");
    assert!(!page.contains("a: "), "{page}");
}

#[test]
fn php_constructor_omitted_field_reports_the_value_the_constructor_supplies() {
    let api = make_minimal_api("0.1.0");
    let owner = TypeDef {
        name: "Config".to_string(),
        has_default: true,
        fields: vec![
            make_field("name", TypeRef::String, false, None),
            make_field(
                "extra",
                TypeRef::Vec(Box::new(TypeRef::Json)),
                false,
                Some(DefaultValue::Empty),
            ),
        ],
        ..Default::default()
    };
    let rendered = format_field_default_for_type(&owner.fields[1], Language::Php, &api, TEST_PREFIX, Some(&owner));
    assert!(!rendered.contains("from_json"), "{rendered}");
}

#[test]
fn php_bare_enum_default_does_not_make_a_named_constructor() {
    let mut api = make_minimal_api("0.1.0");
    api.enums.push(crate::core::ir::EnumDef {
        name: "Mode".to_string(),
        variants: vec![crate::core::ir::EnumVariant {
            name: "Fast".to_string(),
            ..Default::default()
        }],
        ..Default::default()
    });
    let mut mode = make_field(
        "mode",
        TypeRef::Named("Mode".to_string()),
        false,
        Some(DefaultValue::EnumVariant("Fast".to_string())),
    );
    mode.default = Some("/* serde(default) */".to_string());
    let owner = TypeDef {
        name: "Config".to_string(),
        has_default: true,
        has_serde: true,
        fields: vec![
            mode,
            make_field(
                "extra",
                TypeRef::Vec(Box::new(TypeRef::Json)),
                false,
                Some(DefaultValue::Empty),
            ),
        ],
        ..Default::default()
    };
    let rendered = format_field_default_for_type(&owner.fields[1], Language::Php, &api, TEST_PREFIX, Some(&owner));
    assert!(rendered.contains("where the binding provides it"), "{rendered}");
}

#[test]
fn dart_duration_argument_uses_the_duration_type() {
    let api = make_minimal_api("0.1.0");
    let func = make_function(
        "wait",
        vec![make_param("timeout", TypeRef::Duration, false)],
        TypeRef::Unit,
        false,
        None,
    );

    let example =
        render_function_example_with_api(&func, Language::Dart, TEST_PREFIX, TEST_CRATE_NAME, &api, "DemoBridge");

    assert!(
        example.contains("await DemoBridge.wait(Duration(seconds: 1));"),
        "{example}"
    );
}

#[test]
fn dart_ffi_style_example_calls_the_top_level_function() {
    let cfg: crate::core::config::NewAlefConfig = toml::from_str(
        r#"
[workspace]
languages = ["dart"]

[[crates]]
name = "mylib"
sources = ["src/lib.rs"]

[crates.dart]
style = "ffi"
"#,
    )
    .expect("valid toml");
    let config = cfg.resolve().expect("resolve ok").remove(0);
    let mut api = make_minimal_api("0.1.0");
    api.functions
        .push(make_function("run", vec![], TypeRef::Unit, false, None));

    let files = crate::docs::generate_docs(&api, &config, &[Language::Dart], "docs").expect("docs generate");
    let page = files
        .iter()
        .find(|file| file.path.ends_with("api-dart.md"))
        .expect("Dart page");

    assert!(page.content.contains("await run();"), "{}", page.content);
    assert!(!page.content.contains("Bridge.run"), "{}", page.content);
}
