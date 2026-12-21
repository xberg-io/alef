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
    let example = render_function_example_with_api(
        &func,
        Language::Dart,
        TEST_PREFIX,
        TEST_CRATE_NAME,
        &api,
        false,
        "DemoBridge",
    );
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

    let example = render_function_example_with_api(
        &func,
        Language::Dart,
        TEST_PREFIX,
        TEST_CRATE_NAME,
        &api,
        false,
        "DemoBridge",
    );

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
    let example = render_function_example_with_api(
        &func,
        Language::Elixir,
        TEST_PREFIX,
        TEST_CRATE_NAME,
        &api,
        false,
        "DemoBridge",
    );
    assert!(example.contains("extract(input: %{}, config: %{})"), "{example}");
    let mut table = String::new();
    crate::docs::language_pages::push_parameters_table_for_test(
        &mut table,
        &func.params,
        &std::collections::HashMap::new(),
        Language::Elixir,
        TEST_PREFIX,
        &api,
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
    assert!(rendered.contains("from_json()"), "{rendered}");
    assert!(rendered.contains("1000"), "{rendered}");
    let _ = &mut api;
}

/// The facade drops keyword `opts` for a function whose parameter carries a trait bridge and
/// emits positional arities, so the reference page must not show keywords for it.
#[test]
fn elixir_bridged_options_param_stays_positional_in_signature_and_example() {
    let mut api = make_minimal_api("0.1.0");
    defaultable_config(&mut api, "ExtractInput");
    defaultable_config(&mut api, "ExtractionConfig");
    api.functions.push(make_function(
        "extract",
        vec![
            make_param("input", TypeRef::Named("ExtractInput".to_string()), false),
            make_param("config", TypeRef::Named("ExtractionConfig".to_string()), false),
        ],
        TypeRef::Named("ExtractionResult".to_string()),
        true,
        None,
    ));
    let mut config = crate::docs::test_helpers::make_test_config();
    config.replace_trait_bridges(vec![crate::core::config::TraitBridgeConfig {
        trait_name: "Visitor".to_string(),
        bind_via: crate::core::config::BridgeBinding::OptionsField,
        options_type: Some("ExtractionConfig".to_string()),
        ..Default::default()
    }]);

    let files = crate::docs::generate_docs(&api, &config, &[Language::Elixir], "docs").expect("docs generate");
    let page = files
        .iter()
        .find(|file| file.path.ends_with("api-elixir.md"))
        .expect("Elixir page");

    assert!(page.content.contains("def extract(input, config)"), "{}", page.content);
    assert!(page.content.contains("extract(%{}, %{})"), "{}", page.content);
}
