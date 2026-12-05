use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::NewAlefConfig;
use crate::core::ir::ApiSurface;
use crate::test_support::{spawn_from_stable_dir, toolchain};

#[path = "fixtures/serde_custom_input_types.rs"]
mod custom_input_oracle;

fn extracted_api(source: &str) -> ApiSurface {
    let directory = tempfile::tempdir().expect("create source directory");
    let path = directory.path().join("lib.rs");
    std::fs::write(&path, source).expect("write real Rust source");
    crate::extract::extractor::extract(&[path.as_path()], "sample", "0.1.0", None).expect("extract actual Rust source")
}

fn fixture_api() -> ApiSurface {
    extracted_api(include_str!("fixtures/serde_contract_types.rs"))
}

fn configuration() -> crate::core::config::ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .expect("parse fixture configuration");
    config.resolve().expect("resolve configuration").remove(0)
}

fn generated_swift() -> String {
    let files = SwiftBackend
        .generate_bindings(&fixture_api(), &configuration())
        .unwrap();
    let matches: Vec<_> = files
        .iter()
        .filter(|file| file.path.extension().is_some_and(|extension| extension == "swift"))
        .filter(|file| file.content.contains("public struct Options:"))
        .collect();
    assert_eq!(matches.len(), 1, "select the actual generated DTO facade");
    matches[0].content.clone()
}

fn declaration<'a>(source: &'a str, name: &str) -> &'a str {
    let marker = format!("public struct {name}:");
    let start = source.find(&marker).expect("generated public struct");
    let end = start + source[start..].find("\n}").expect("top-level closing brace") + 2;
    &source[start..end]
}

#[test]
fn should_retain_real_container_unknown_field_policy_in_extracted_metadata() {
    let api = fixture_api();
    assert_eq!(api.types.len(), 3);
    for (name, expected) in [("Budget", true), ("Options", true), ("Permissive", false)] {
        let ty = api.types.iter().find(|ty| ty.name == name).unwrap();
        let metadata = serde_json::to_value(ty).unwrap();
        assert_eq!(
            metadata["serde_deserialization"]["deny_unknown_fields"]
                .as_bool()
                .unwrap_or(false),
            expected,
            "{name}: {metadata}"
        );
    }
}

#[test]
fn should_distinguish_absent_and_null_defaults_in_existing_owner_decoders() {
    let source = generated_swift();
    let budget = declaration(&source, "Budget");
    for field in ["maxTokens", "optionalLimit"] {
        assert!(budget.contains(&format!("if container.contains(.{field})")), "{budget}");
    }
    assert!(budget.contains("try container.decode(UInt32.self, forKey: .maxTokens)"));
    assert!(budget.contains("try container.decodeIfPresent(UInt32.self, forKey: .optionalLimit)"));
    assert!(!budget.contains("forKey: .maxTokens) ?? 512"), "{budget}");
    assert!(!budget.contains("forKey: .optionalLimit) ?? 5"), "{budget}");
}

#[test]
fn should_leave_ordinary_struct_unknown_key_policy_permissive() {
    let source = generated_swift();
    let ordinary = declaration(&source, "Permissive");
    assert!(!ordinary.contains("public init(from decoder:"), "{ordinary}");
}

#[test]
fn should_keep_a_strict_flatten_shape_opaque_instead_of_claiming_incorrect_keys() {
    let source = "#[derive(Clone, serde::Serialize, serde::Deserialize)]\n\
        #[serde(deny_unknown_fields)]\n\
        pub struct Unsupported { #[serde(flatten)] pub extra: std::collections::HashMap<String, String> }";
    let files = SwiftBackend
        .generate_bindings(&extracted_api(source), &configuration())
        .expect("a strict flatten contract Swift cannot reproduce stays opaque");
    assert!(
        files
            .iter()
            .any(|file| file.content.contains("typealias Unsupported = RustBridge.Unsupported")),
        "the strict flatten type must keep the opaque alias"
    );
}

fn swift_program() -> String {
    let source = generated_swift();
    let mut templates = minijinja::Environment::new();
    templates
        .add_template("probe", include_str!("fixtures/serde_contract.swift.jinja"))
        .expect("parse serialization probe template");
    templates
        .get_template("probe")
        .unwrap()
        .render(crate::alef_context! {
            budget_declaration => declaration(&source, "Budget"),
            options_declaration => declaration(&source, "Options"),
            permissive_declaration => declaration(&source, "Permissive"),
        })
        .expect("render exact generated public declarations")
}

#[test]
fn should_execute_real_generated_swift_serde_contract_cases() {
    let Some(swift) = toolchain::SWIFT.open() else { return };
    let directory = tempfile::tempdir().expect("create Swift probe directory");
    let path = directory.path().join("probe.swift");
    std::fs::write(&path, swift_program()).expect("write actual generated Swift DTO bodies");
    let output = spawn_from_stable_dir(swift).arg(&path).output().unwrap();
    let stdout = String::from_utf8(output.stdout).unwrap();
    let stderr = String::from_utf8_lossy(&output.stderr);
    let report: serde_json::Value = serde_json::from_str(&stdout)
        .unwrap_or_else(|error| panic!("Swift probe emitted no JSON results: {error}\n{stdout}\n{stderr}"));
    assert_eq!(report["collected"], 16, "{report}");
    assert_eq!(report["cases"].as_array().unwrap().len(), 16, "{report}");
    assert_eq!(report["failed"], 0, "{report}");
    assert_eq!(report["passed"], 16, "{report}");
    assert!(output.status.success(), "{report}\n{stderr}");
}

#[test]
fn should_confirm_custom_input_codecs_accept_strings_in_real_rust_serde() {
    use custom_input_oracle::{AliasRead, AliasWith, StrictAliasRead, StrictRead, StrictWith};

    let canonical = serde_json::json!({"value": "7"});
    let alias = serde_json::json!({"legacy": "7"});
    assert_eq!(
        serde_json::from_value::<StrictRead>(canonical.clone()).unwrap().value,
        7
    );
    assert_eq!(
        serde_json::from_value::<StrictAliasRead>(canonical.clone())
            .unwrap()
            .value,
        7
    );
    assert_eq!(serde_json::from_value::<StrictWith>(canonical).unwrap().value, 7);
    assert_eq!(serde_json::from_value::<AliasRead>(alias.clone()).unwrap().value, 7);
    assert_eq!(
        serde_json::from_value::<StrictAliasRead>(alias.clone()).unwrap().value,
        7
    );
    assert_eq!(serde_json::from_value::<AliasWith>(alias).unwrap().value, 7);
    let number = serde_json::json!({"value": 7});
    let alias_number = serde_json::json!({"legacy": 7});
    assert!(serde_json::from_value::<StrictRead>(number.clone()).is_err());
    assert!(serde_json::from_value::<StrictAliasRead>(number.clone()).is_err());
    assert!(serde_json::from_value::<StrictWith>(number).is_err());
    assert!(serde_json::from_value::<AliasRead>(alias_number.clone()).is_err());
    assert!(serde_json::from_value::<StrictAliasRead>(alias_number.clone()).is_err());
    assert!(serde_json::from_value::<AliasWith>(alias_number).is_err());
}

#[test]
fn should_reject_custom_input_codecs_only_for_strict_types() {
    let api = extracted_api(include_str!("fixtures/serde_custom_input_types.rs"));
    assert_eq!(
        api.types.len(),
        5,
        "both input codecs in both guarded modes plus the strict alias shape must be examined"
    );
    let mut opaque = Vec::new();
    let mut first_class = Vec::new();
    for owner in &api.types {
        let mut selected = api.clone();
        selected.types = vec![owner.clone()];
        let files = SwiftBackend
            .generate_bindings(&selected, &configuration())
            .unwrap_or_else(|error| panic!("{} must generate: {error}", owner.name));
        let generated = files
            .iter()
            .find(|file| file.path.ends_with("Sample.swift"))
            .expect("the Swift facade");
        if generated
            .content
            .contains(&format!("typealias {} = RustBridge.{}", owner.name, owner.name))
        {
            opaque.push(owner.name.clone());
        } else {
            assert!(
                generated.content.contains(&format!("public struct {}:", owner.name)),
                "{} must be either opaque or a first-class struct",
                owner.name
            );
            first_class.push(owner.name.clone());
        }
    }
    assert_eq!(
        opaque,
        vec!["StrictRead", "StrictWith", "StrictAliasRead"],
        "a strict policy whose codecs Swift cannot reproduce keeps the opaque alias"
    );
    assert_eq!(
        first_class,
        vec!["AliasRead", "AliasWith"],
        "a permissive type decodes its aliases instead of going opaque"
    );
}

fn assert_policy_control_generates(container: &str, fields: &str) {
    let source =
        format!("#[derive(Clone, serde::Serialize, serde::Deserialize)] {container} pub struct Control {{ {fields} }}");
    let api = extracted_api(&source);
    assert_eq!(api.types.len(), 1);
    let files = SwiftBackend.generate_bindings(&api, &configuration()).unwrap();
    assert_eq!(
        files
            .iter()
            .filter(|file| file.content.contains("public struct Control:"))
            .count(),
        1,
        "positive control must produce the actual public Swift facade"
    );
}

#[test]
fn should_preserve_unguarded_custom_input_and_serialization_only_swift_behavior() {
    for attribute in ["deserialize_with = \"digits::deserialize\"", "with = \"digits\""] {
        assert_policy_control_generates("", &format!("#[serde({attribute})] pub value: u32"));
        assert_policy_control_generates(
            "",
            &format!("#[serde({attribute})] pub value: u32, #[serde(skip)] pub cache: Option<u32>"),
        );
    }
    for (container, alias) in [
        ("#[serde(deny_unknown_fields)]", ""),
        ("", "#[serde(alias = \"legacy\")]"),
    ] {
        assert_policy_control_generates(
            container,
            &format!("{alias} #[serde(serialize_with = \"digits::serialize\")] pub value: u32"),
        );
    }
}

#[test]
fn should_ignore_custom_input_codecs_on_fully_skipped_swift_caches() {
    for attribute in ["deserialize_with = \"digits::deserialize\"", "with = \"digits\""] {
        assert_policy_control_generates(
            "#[serde(deny_unknown_fields)]",
            &format!("pub value: u32, #[serde(skip, {attribute})] pub cache: Option<u32>"),
        );
    }
}

fn configuration_with_swift(swift: &str) -> crate::core::config::ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(&format!(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n\
         [crates.swift]\n{swift}\n"
    ))
    .expect("parse fixture configuration");
    config.resolve().expect("resolve configuration").remove(0)
}

fn custom_input_type(name: &str) -> ApiSurface {
    let mut api = extracted_api(include_str!("fixtures/serde_custom_input_types.rs"));
    api.types.retain(|ty| ty.name == name);
    assert_eq!(api.types.len(), 1, "select {name}");
    api
}

#[test]
fn should_generate_a_listed_strict_custom_input_type_as_a_permissive_dto() {
    let unlisted_files = SwiftBackend
        .generate_bindings(&custom_input_type("StrictRead"), &configuration())
        .expect("an unlisted strict type with a custom codec keeps the opaque alias");
    assert!(
        unlisted_files
            .iter()
            .any(|file| file.content.contains("typealias StrictRead = RustBridge.StrictRead")),
        "control: the unlisted strict type must stay opaque, not fail generation"
    );

    let config = configuration_with_swift("lenient_serde_types = [\"StrictRead\"]");
    let files = SwiftBackend
        .generate_bindings(&custom_input_type("StrictRead"), &config)
        .expect("a lenient strict type must generate");
    let file = files
        .iter()
        .find(|file| file.content.contains("public struct StrictRead:"))
        .expect("generated StrictRead DTO");
    let dto = declaration(&file.content, "StrictRead");
    assert!(dto.contains("public let value: UInt32"), "{dto}");
    assert!(!dto.contains("public init(from decoder:"), "{dto}");
}

/// Issue #1012: `lenient_serde_types` clears `deny_unknown_fields` but keeps the aliases
/// extracted from the source. Aliases are not a strict-key contract. A strict type that carries
/// one, plus the custom input codec extraction guarded because of it, must be generated once
/// it is listed as lenient. Without the entry the type is rejected.
#[test]
fn should_generate_a_listed_strict_alias_type_despite_its_custom_input_codec() {
    let owner = custom_input_type("StrictAliasRead");
    let policy = &owner.types[0].serde_deserialization;
    assert!(policy.deny_unknown_fields, "the source type is strict");
    assert_eq!(
        policy.field_aliases["value"],
        vec!["legacy".to_owned()],
        "the alias survives the lenient policy reset"
    );
    assert!(
        policy
            .unsupported_field_attributes
            .iter()
            .any(|attribute| attribute == "deserialize_with"),
        "extraction records the custom input codec: {policy:?}"
    );

    let unlisted_files = SwiftBackend
        .generate_bindings(&owner, &configuration())
        .expect("an unlisted strict alias type keeps the opaque alias");
    assert!(
        unlisted_files.iter().any(|file| file
            .content
            .contains("typealias StrictAliasRead = RustBridge.StrictAliasRead")),
        "control: the unlisted strict alias type must stay opaque, not fail generation"
    );

    let config = configuration_with_swift("lenient_serde_types = [\"StrictAliasRead\"]");
    let files = SwiftBackend
        .generate_bindings(&owner, &config)
        .expect("a lenient strict type with aliases must generate");
    let file = files
        .iter()
        .find(|file| file.content.contains("public struct StrictAliasRead:"))
        .expect("generated StrictAliasRead DTO");
    let dto = declaration(&file.content, "StrictAliasRead");
    assert!(dto.contains("public let value: UInt32"), "{dto}");
    assert!(
        dto.contains("\"legacy\""),
        "the retained alias must still be decoded: {dto}"
    );
    assert!(
        !dto.contains("Unknown field"),
        "the cleared strict policy must not reject unknown keys: {dto}"
    );
}

#[test]
fn should_relax_only_the_listed_strict_type() {
    let mut api = extracted_api(include_str!("fixtures/serde_custom_input_types.rs"));
    api.types
        .retain(|ty| ty.name == "StrictRead" || ty.name == "StrictWith");
    let config = configuration_with_swift("lenient_serde_types = [\"StrictWith\"]");
    let files = SwiftBackend
        .generate_bindings(&api, &config)
        .expect("the unlisted strict StrictRead stays opaque and the listed StrictWith promotes");
    let generated = files
        .iter()
        .find(|file| file.path.ends_with("Sample.swift"))
        .expect("the Swift facade");
    assert!(
        generated
            .content
            .contains("typealias StrictRead = RustBridge.StrictRead"),
        "an unlisted strict type keeps the opaque alias"
    );
    assert!(
        generated.content.contains("public struct StrictWith:"),
        "a listed lenient type becomes a first-class struct"
    );
    api.types.retain(|ty| ty.name == "StrictWith");
    SwiftBackend
        .generate_bindings(&api, &config)
        .expect("the listed StrictWith generates");
}

#[test]
fn should_reject_lenient_entries_that_name_no_strict_type() {
    for (name, case) in [("AliasRead", "a permissive type"), ("Missing", "an unknown type")] {
        let config = configuration_with_swift(&format!("lenient_serde_types = [\"{name}\"]"));
        let error = SwiftBackend
            .generate_bindings(&custom_input_type("AliasRead"), &config)
            .expect_err(case);
        assert!(
            error.to_string().contains(&format!(
                "lenient_serde_types entry '{name}' names no type with serde(deny_unknown_fields)"
            )),
            "{case}: {error}"
        );
    }
}
