//! Every field serde writes reaches the Swift caller: typed where Swift has a form, `JSONValue`
//! where it does not (#1260).

#![allow(clippy::print_stdout, reason = "native fixture artifact and case receipts")]

use super::owned_values_tests::{run, write};
use crate::backends::swift::SwiftBackend;
use crate::core::backend::Backend;
use crate::core::config::{NewAlefConfig, ResolvedCrateConfig};
use crate::core::ir::ApiSurface;
use std::path::Path;

const CORE: &str = include_str!("../../../../tests/fixtures/swift_lossless_fields/core.rs.txt");

fn fixture(root: &Path) -> (ApiSurface, ResolvedCrateConfig) {
    write(root, "src/lib.rs", CORE);
    let source = root.join("src/lib.rs");
    let api = crate::extract::extractor::extract(&[source.as_path()], "sample_core", "0.0.0", None).unwrap();
    let config: NewAlefConfig = toml::from_str(
        "[workspace]\nlanguages = [\"swift\"]\n[[crates]]\nname = \"sample_core\"\nsources = [\"src/lib.rs\"]\n",
    )
    .unwrap();
    (api, config.resolve().unwrap().remove(0))
}

fn facade(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    SwiftBackend
        .generate_bindings(api, config)
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("Sources/SampleCore/SampleCore.swift"))
        .unwrap()
        .content
}

/// The e2e suite asserting the fields the issue reports as skipped.
fn suite(api: &ApiSurface, config: &ResolvedCrateConfig) -> String {
    suite_for(
        api,
        config,
        &[
            ("equals", "images[0].width", serde_json::json!(3)),
            ("count_equals", "images", serde_json::json!(1)),
            ("not_empty", "pages", serde_json::Value::Null),
            ("not_empty", "thumbnail", serde_json::Value::Null),
        ],
    )
}

fn suite_for(api: &ApiSurface, config: &ResolvedCrateConfig, cases: &[(&str, &str, serde_json::Value)]) -> String {
    use crate::e2e::codegen::{E2eCodegen, swift::SwiftE2eCodegen};
    use crate::e2e::config::{CallConfig, E2eConfig};
    use crate::e2e::fixture::{Assertion, Fixture, FixtureGroup};
    let assertions = cases
        .iter()
        .map(|(kind, field, value)| Assertion {
            assertion_type: (*kind).into(),
            field: Some((*field).into()),
            value: (!value.is_null()).then(|| value.clone()),
            ..Default::default()
        })
        .collect();
    let e2e = E2eConfig {
        call: CallConfig {
            function: "extract".into(),
            ..Default::default()
        },
        ..Default::default()
    };
    SwiftE2eCodegen
        .generate(
            &[FixtureGroup {
                category: "lossless".into(),
                fixtures: vec![Fixture {
                    id: "lossless_fields".into(),
                    assertions,
                    ..Default::default()
                }],
            }],
            &e2e,
            config,
            &api.types,
            &api.enums,
            &api.functions,
            &api.errors,
        )
        .unwrap()
        .into_iter()
        .find(|file| file.path.ends_with("LosslessTests.swift"))
        .unwrap()
        .content
}

#[test]
fn the_e2e_suite_asserts_the_byte_fields_instead_of_skipping_them() {
    let root = tempfile::tempdir().unwrap();
    let (api, config) = fixture(root.path());
    let suite = suite(&api, &config);
    assert!(!suite.contains("skipped:"), "{suite}");
}

#[test]
fn the_e2e_suite_asserts_the_stand_in_fields_instead_of_skipping_them() {
    let root = tempfile::tempdir().unwrap();
    let (api, config) = fixture(root.path());
    let suite = suite_for(
        &api,
        &config,
        &[
            ("equals", "initial", serde_json::json!("x")),
            ("not_empty", "elapsed", serde_json::Value::Null),
            ("is_empty", "checksum", serde_json::Value::Null),
        ],
    );
    assert!(!suite.contains("skipped:"), "{suite}");
    assert!(suite.contains("decode(JSONValue.self"), "{suite}");
    assert_eq!(suite.matches(".object([:])].contains(result.").count(), 2, "{suite}");
}

#[test]
fn the_e2e_suite_never_compares_data_with_a_fixture_value() {
    let root = tempfile::tempdir().unwrap();
    let (api, config) = fixture(root.path());
    let suite = suite_for(
        &api,
        &config,
        &[
            ("equals", "thumbnail", serde_json::json!("AQID")),
            ("contains", "pages[0]", serde_json::json!("x")),
        ],
    );
    assert_eq!(suite.matches("is a byte buffer").count(), 4, "{suite}");
    assert!(!suite.contains("result.thumbnail"), "{suite}");
}

#[test]
fn an_excluded_byte_field_is_not_decoded_from_null() {
    let root = tempfile::tempdir().unwrap();
    let (api, mut config) = fixture(root.path());
    config.swift.get_or_insert_default().exclude_fields = vec!["Attachment.data".into()];
    let facade = facade(&api, &config);
    assert!(facade.contains("self.data = Data()"), "{facade}");
}

#[test]
fn every_serialized_field_is_a_stored_property() {
    let root = tempfile::tempdir().unwrap();
    let (api, config) = fixture(root.path());
    let facade = facade(&api, &config);
    for property in [
        "public struct Document",
        "public let images: [Image]?",
        "public let data: Data\n",
        "public let thumbnail: Data?",
        "public let pages: [Data]?",
        "public let named: [String: Data]?",
        "public let source: JSONValue?",
        "public let elapsed: JSONValue?",
        "public let initial: JSONValue?",
        "public let matrix: JSONValue?",
        "public let ports: JSONValue?",
        "public let coded: JSONValue?",
        "public let checksum: JSONValue?",
        "public let stamped: JSONValue?",
        "public let history: JSONValue?",
        "public let chain: Node?",
        "public let next: JSONValue?",
        "public typealias Stamp = RustBridge.Stamp",
    ] {
        assert!(facade.contains(property), "missing `{property}`:\n{facade}");
    }
}

#[test]
#[ignore = "requires SwiftPM and compiling the actual Rust bridge"]
fn fields_without_a_typed_form_survive_a_native_round_trip() {
    if let Some(root) = std::env::var_os("ALEF_SWIFT_OWNED_MATERIALIZE") {
        crate::backends::swift::gen_bindings::bridge_artifacts::materialize_from_build_output(
            "sample_core-swift",
            Path::new("packages/swift"),
            Path::new(&root),
        )
        .unwrap();
        return;
    }
    let root = tempfile::Builder::new()
        .prefix("alef-1260-native-")
        .tempdir()
        .unwrap()
        .keep();
    println!("lossless_field_artifacts={}", root.display());
    let (api, config) = fixture(&root);
    for file in SwiftBackend
        .generate_bindings(&api, &config)
        .unwrap()
        .into_iter()
        .chain(
            crate::backends::ffi::FfiBackend
                .generate_bindings(&api, &config)
                .unwrap(),
        )
        .chain(crate::scaffold::languages::scaffold_ffi(&api, &config).unwrap())
    {
        write(&root, file.path.to_str().unwrap(), &file.content);
    }
    for (name, content) in [
        (
            "Cargo.toml",
            include_str!("../../../../tests/fixtures/swift_lossless_fields/core_Cargo.toml"),
        ),
        (
            "mise.toml",
            include_str!("../../../../tests/fixtures/swift_lossless_fields/mise.toml"),
        ),
        (
            "Package.swift",
            include_str!("../../../../tests/fixtures/swift_lossless_fields/Package.swift"),
        ),
        (
            "probe/main.swift",
            include_str!("../../../../tests/fixtures/swift_lossless_fields/main.swift"),
        ),
        (
            "packages/swift/Sources/RustBridgeC/module.modulemap",
            include_str!("../../../../tests/fixtures/swift_lossless_fields/module.modulemap"),
        ),
    ] {
        write(&root, name, content);
    }
    write(&root, "tests/LosslessTests.swift", &suite(&api, &config));
    for task in ["rust", "materialize", "swift", "suite"] {
        let output = run(&root, task, "", task == "materialize");
        assert!(output.success, "{root:?} {task}: {}\n{}", output.stdout, output.stderr);
        if task == "swift" {
            assert_eq!(
                output.stdout.matches("lossless_field_verified=").count(),
                19,
                "{}",
                output.stdout
            );
        }
    }
}
