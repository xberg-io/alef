use std::collections::{BTreeMap, HashSet};

use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;

#[path = "fixtures/serde_skipped_cache_types.rs"]
mod oracle;

fn extract(source: &str) -> ApiSurface {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("lib.rs");
    std::fs::write(&path, source).unwrap();
    crate::extract::extractor::extract(&[path.as_path()], "sample", "0.1.0", None).unwrap()
}

fn configuration() -> ResolvedCrateConfig {
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    config.resolve().unwrap().remove(0)
}

#[test]
fn should_observe_rust_serde_skipped_cache_defaults_and_strict_wire_keys() {
    let valid = [
        serde_json::json!({}),
        serde_json::json!({"enabled_processors": ["keep"], "disabled_processors": ["skip"]}),
        serde_json::json!({"only": ["keep"]}),
    ];
    assert_eq!(valid.len(), 3);
    for input in valid {
        let parsed: oracle::ProcessorOptions = serde_json::from_value(input).unwrap();
        assert!(parsed.enabled);
        assert!(parsed.enabled_set.is_none() && parsed.disabled_set.is_none());
    }
    let mut parsed: oracle::ProcessorOptions = serde_json::from_value(serde_json::json!({"only": ["keep"]})).unwrap();
    parsed.enabled_set = Some(HashSet::from(["cached-allowed".to_owned()]));
    parsed.disabled_set = Some(HashSet::from(["cached-denied".to_owned()]));
    assert_eq!(
        serde_json::to_value(parsed).unwrap(),
        serde_json::json!({"enabled": true, "enabled_processors": ["keep"], "disabled_processors": null})
    );
    let rejected = [
        "enabled_set",
        "disabled_set",
        "old_enabled_set",
        "old_disabled_set",
        "alien",
    ];
    assert_eq!(rejected.len(), 5);
    for key in rejected {
        let input = serde_json::json!({(key): ["untrusted"]});
        let error = serde_json::from_value::<oracle::ProcessorOptions>(input).unwrap_err();
        assert!(error.to_string().contains("unknown field"), "{key}: {error}");
    }
}

fn generated_declaration(api: &ApiSurface) -> String {
    let files = SwiftBackend
        .generate_bindings(api, &configuration())
        .expect("valid strict Rust DTO with fully-skipped public caches must generate");
    let marker = "public struct ProcessorOptions:";
    let matching: Vec<_> = files.iter().filter(|file| file.content.contains(marker)).collect();
    assert_eq!(matching.len(), 1, "actual full backend must emit one public DTO facade");
    let source = &matching[0].content;
    let start = source.find(marker).unwrap();
    let end = start + source[start..].find("\n}").expect("outer generated declaration end") + 2;
    source[start..end].to_owned()
}

fn assert_directional_skip_stays_opaque() {
    for attribute in ["skip_deserializing", "skip_serializing"] {
        let source = format!(
            concat!(
                "#[derive(Clone, serde::Serialize, serde::Deserialize)] #[serde(deny_unknown_fields)] ",
                "pub struct Directional {{ pub name: String, #[serde({attribute})] pub cache: Option<String> }}"
            ),
            attribute = attribute,
        );
        let api = extract(&source);
        assert_eq!(api.types.len(), 1);
        let files = SwiftBackend
            .generate_bindings(&api, &configuration())
            .expect("a directional skip Swift cannot model keeps the opaque alias");
        assert!(
            files
                .iter()
                .any(|file| file.content.contains("typealias Directional = RustBridge.Directional")),
            "directional skip must stay opaque until its distinct wire policy is modeled"
        );
    }
}

fn assert_serialized_keys(declaration: &str) {
    let keys = declaration
        .split("enum CodingKeys:")
        .nth(1)
        .expect("real generated wire keys");
    let cases: Vec<_> = keys
        .split("\n    }")
        .next()
        .unwrap()
        .lines()
        .map(str::trim)
        .filter_map(|line| line.strip_prefix("case "))
        .collect();
    assert_eq!(cases.len(), 3, "exactly three actual CodingKey declarations");
    let keys: BTreeMap<_, _> = cases
        .into_iter()
        .map(|case| match case.split_once('=') {
            Some((name, value)) => (
                name.trim(),
                value
                    .trim()
                    .strip_prefix('"')
                    .and_then(|value| value.strip_suffix('"'))
                    .expect("explicit string CodingKey wire value"),
            ),
            None => (case, case),
        })
        .collect();
    assert_eq!(
        keys,
        BTreeMap::from([
            ("enabled", "enabled"),
            ("enabledProcessors", "enabled_processors"),
            ("disabledProcessors", "disabled_processors")
        ])
    );
}

#[test]
fn should_generate_strict_dtos_with_public_caches_but_without_skipped_wire_keys() {
    let api = extract(include_str!("fixtures/serde_skipped_cache_types.rs"));
    assert_eq!(api.types.len(), 1);
    let ty = &api.types[0];
    assert_eq!(ty.name, "ProcessorOptions");
    assert!(ty.serde_deserialization.deny_unknown_fields && !ty.has_private_fields);
    assert_eq!(ty.fields.len(), 5);
    assert!(ty.fields.iter().all(|field| !field.binding_excluded));
    assert_eq!(ty.fields.iter().filter(|field| field.serde_skip).count(), 2);
    let declaration = generated_declaration(&api);
    for property in [
        "enabled: Bool",
        "enabledProcessors: [String]?",
        "disabledProcessors: [String]?",
        "enabledSet: [String]?",
        "disabledSet: [String]?",
    ] {
        assert!(declaration.contains(&format!("public let {property}")), "{declaration}");
    }
    assert_serialized_keys(&declaration);
    assert!(declaration.contains("self.enabledSet = nil"), "{declaration}");
    assert!(declaration.contains("self.disabledSet = nil"), "{declaration}");
    assert!(!declaration.contains("old_enabled_set") && !declaration.contains("old_disabled_set"));
    assert_directional_skip_stays_opaque();
}

fn private_cache_source(container: &str, internal_attributes: &str) -> String {
    format!(
        "#[derive(Default, serde::Serialize, serde::Deserialize)] {container} pub struct Document {{ \
         pub content: String, \
         #[serde(skip)] #[cfg_attr(alef, alef(skip))] pub rendered: Option<String>, \
         {internal_attributes} pub(crate) internal: Option<Internal>, }}"
    )
}

fn generate_document(source: &str) -> anyhow::Result<String> {
    let api = extract(source);
    assert_eq!(api.types.len(), 1);
    assert!(api.types[0].has_private_fields);
    let files = SwiftBackend.generate_bindings(&api, &configuration())?;
    Ok(files.into_iter().map(|file| file.content).collect())
}

#[test]
fn should_generate_first_class_struct_when_private_fields_never_reach_serde() {
    let source = private_cache_source("", "#[serde(skip)] #[cfg_attr(alef, alef(skip))]");

    let generated = generate_document(&source).expect("unobserved private state must not fail generation");

    assert!(generated.contains("public struct Document:"), "{generated}");
    assert!(generated.contains("public let content: String"), "{generated}");
}

#[test]
fn should_generate_first_class_struct_for_strict_dto_with_unobserved_private_fields() {
    let public_cache = private_cache_source(
        "#[serde(deny_unknown_fields)]",
        "#[serde(skip)] #[cfg_attr(alef, alef(skip))]",
    );
    let private_cache_only = "#[derive(Default, serde::Serialize, serde::Deserialize)] #[serde(deny_unknown_fields)] \
         pub struct Document { pub content: String, \
         #[serde(skip)] #[cfg_attr(alef, alef(skip))] pub(crate) internal: Option<Internal>, }";

    for source in [public_cache.as_str(), private_cache_only] {
        let generated = generate_document(source).expect("strict DTO with unobserved private state must generate");

        assert!(generated.contains("public struct Document:"), "{generated}");
        assert!(
            !generated.contains("typealias Document = RustBridge.Document"),
            "{generated}"
        );
        assert!(
            generated.contains("AlefWireKey"),
            "strict keys must still be enforced:\n{generated}"
        );
    }
}

#[test]
fn should_keep_opaque_alias_for_strict_dto_when_serde_reads_a_private_field() {
    let source = private_cache_source("#[serde(deny_unknown_fields)]", "");

    let generated = generate_document(&source).expect("strict DTO with serialized private state must generate");

    assert!(
        generated.contains("typealias Document = RustBridge.Document"),
        "{generated}"
    );
}

#[test]
fn should_reject_skipped_field_dto_when_serde_reads_a_private_field() {
    for internal_attributes in ["#[cfg_attr(alef, alef(skip))]", ""] {
        let source = private_cache_source("", internal_attributes);

        let error = generate_document(&source).expect_err("serde reads this private field");

        assert!(
            format!("{error:#}").contains("Swift DTO 'Document' cannot preserve strict keys with unexposed fields"),
            "{error:#}"
        );
    }
}
